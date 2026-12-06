//! HTTP content-encoding 工具。
//!
//! reqwest 的自动解压已禁用（为了透传 accept-encoding），需要手动解压。
//! 请求侧（如 Codex Desktop 在登录态发压缩请求体）与响应侧（上游压缩响应体）
//! 共用同一套解压逻辑。

use axum::http::header::HeaderMap;
use std::io::Read;

/// 每个解压阶段允许输出的最大字节数。
///
/// 防御解压炸弹：KB 级的 gzip / zstd 载荷可以膨胀到数 GB，直接把应用（以及所有
/// 经由代理的 CLI 会话）拖垮。LLM 的 JSON 请求/响应远小于这个上限。
pub(crate) const MAX_DECOMPRESSED_BYTES: usize = 256 * 1024 * 1024;

/// 解压输出超过上限时的哨兵错误。
///
/// 以 `io::Error`（`ErrorKind::InvalidData`）的 inner error 形式返回，调用方可用
/// [`DecompressLimitExceeded::from_io_error`] 识别（例如请求侧映射为 413）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DecompressLimitExceeded {
    pub limit: usize,
}

impl std::fmt::Display for DecompressLimitExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "decompressed body exceeds the {} byte limit", self.limit)
    }
}

impl std::error::Error for DecompressLimitExceeded {}

impl DecompressLimitExceeded {
    fn into_io_error(self) -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::InvalidData, self)
    }

    /// 若 `err` 是解压上限哨兵，返回它。
    pub(crate) fn from_io_error(err: &std::io::Error) -> Option<&Self> {
        err.get_ref()
            .and_then(|inner| inner.downcast_ref::<DecompressLimitExceeded>())
    }
}

/// 从流式解码器读出全部数据，但最多 `limit` 字节；超出即返回哨兵错误。
///
/// 通过 `Read::take(limit + 1)` 限制读取量，解码器最多只会产出 O(limit) 的数据，
/// 不会先把炸弹完整解开再判断大小。
fn read_to_end_limited<R: Read>(reader: R, limit: usize) -> Result<Vec<u8>, std::io::Error> {
    let mut decompressed = Vec::new();
    reader
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut decompressed)?;
    if decompressed.len() > limit {
        return Err(DecompressLimitExceeded { limit }.into_io_error());
    }
    Ok(decompressed)
}

/// 把 content-encoding 值拆成有序 coding 列表（去掉 identity 与空值）。
///
/// HTTP 允许堆叠编码（如 `gzip, zstd`），各 coding 以逗号分隔；亦允许重复
/// content-encoding 头，语义等同逗号拼接（见 [`get_content_encoding`]）。
fn split_codings(content_encoding: &str) -> Vec<&str> {
    content_encoding
        .split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty() && *c != "identity")
        .collect()
}

/// 单个 coding 是否可被解压。
fn is_single_supported(coding: &str) -> bool {
    matches!(
        coding,
        "gzip" | "x-gzip" | "deflate" | "br" | "zstd" | "zst"
    )
}

/// 解压单个 content-coding，输出最多 `limit` 字节。未知编码返回 `Ok(None)`。
fn decompress_single(
    coding: &str,
    body: &[u8],
    limit: usize,
) -> Result<Option<Vec<u8>>, std::io::Error> {
    match coding {
        "gzip" | "x-gzip" => {
            // 保持单 member 语义（不要换成 MultiGzDecoder）。
            let decoder = flate2::read::GzDecoder::new(body);
            read_to_end_limited(decoder, limit).map(Some)
        }
        "deflate" => {
            // RFC 9110: deflate 指 zlib 包裹格式；但部分上游 / 客户端发 raw deflate 流。
            // 先按规范尝试 zlib，失败再回退 raw —— 否则合规来源必然解压失败，
            // 原始压缩字节会被 fail-open 透传给 JSON 解析（#2234 形态 C 之一）。
            match read_to_end_limited(flate2::read::ZlibDecoder::new(body), limit) {
                Ok(decompressed) => Ok(Some(decompressed)),
                // 超限说明 zlib 本身解得通（是个炸弹）：立即报错，
                // 不要回退 raw deflate 把炸弹再解一遍。
                Err(zlib_err) if DecompressLimitExceeded::from_io_error(&zlib_err).is_some() => {
                    Err(zlib_err)
                }
                Err(zlib_err) => {
                    log::debug!("deflate 按 zlib 解压失败（{zlib_err}），回退 raw deflate");
                    read_to_end_limited(flate2::read::DeflateDecoder::new(body), limit).map(Some)
                }
            }
        }
        "br" => {
            let decoder = brotli::Decompressor::new(body, 4096);
            read_to_end_limited(decoder, limit).map(Some)
        }
        "zstd" | "zst" => {
            // Codex 登录态对请求体启用 zstd（Compression::Zstd）；上游也可能 zstd 压缩响应。
            // 与 `zstd::stream::decode_all` 一样支持多帧。
            let decoder = zstd::stream::read::Decoder::with_buffer(body)?;
            read_to_end_limited(decoder, limit).map(Some)
        }
        _ => Ok(None),
    }
}

/// 根据 content-encoding 解压 body 字节，支持堆叠编码（如 `gzip, zstd`）。
///
/// RFC 9110 §8.4：codings 按**应用顺序**列出，故解压须**反向**（最后应用的先解）。
/// 返回 `Ok(None)` 表示存在不受支持的编码、原样透传——此时调用方必须保留
/// content-encoding 头，否则下游（诊断 / 客户端）会把压缩字节误当明文。
///
/// 每个解压阶段的输出上限为 [`MAX_DECOMPRESSED_BYTES`]，超限返回
/// [`DecompressLimitExceeded`] 哨兵错误。
pub(crate) fn decompress_body(
    content_encoding: &str,
    body: &[u8],
) -> Result<Option<Vec<u8>>, std::io::Error> {
    decompress_body_limited(content_encoding, body, MAX_DECOMPRESSED_BYTES)
}

/// 同 [`decompress_body`]，但每个解压阶段（堆叠编码逐层）的输出上限为 `limit` 字节。
pub(crate) fn decompress_body_limited(
    content_encoding: &str,
    body: &[u8],
    limit: usize,
) -> Result<Option<Vec<u8>>, std::io::Error> {
    let codings = split_codings(content_encoding);
    if codings.is_empty() {
        return Ok(None);
    }
    // 任一 coding 不支持就整体放弃解压、保头透传，避免半解码的脏数据。
    if !codings.iter().all(|c| is_single_supported(c)) {
        log::warn!("不支持的 content-encoding: {content_encoding}，跳过解压");
        return Ok(None);
    }

    // 反向解码：列表末尾是最后应用的编码，须最先解。
    let mut data: Option<Vec<u8>> = None;
    for coding in codings.iter().rev() {
        let input = data.as_deref().unwrap_or(body);
        match decompress_single(coding, input, limit)? {
            Some(decompressed) => data = Some(decompressed),
            // 上面 is_single_supported 已校验，理论不会发生；防御性兜底。
            None => return Ok(None),
        }
    }
    Ok(data)
}

/// 该 content-encoding（含堆叠，如 `gzip, zstd`）是否全部可被解压。
///
/// 请求侧用它做闸门：无法解压的压缩体不能透传给 JSON 解析，需直接拒绝。
pub(crate) fn is_supported_content_encoding(content_encoding: &str) -> bool {
    let codings = split_codings(content_encoding);
    !codings.is_empty() && codings.iter().all(|c| is_single_supported(c))
}

/// 从 header 提取 content-encoding（合并重复头，忽略 identity 与空值）。
///
/// HTTP 允许重复 content-encoding 头，语义等同逗号拼接，故用 `get_all` 合并；
/// 返回值可能含多个逗号分隔的 coding，交由 [`decompress_body`] 反向解码。
pub(crate) fn get_content_encoding(headers: &HeaderMap) -> Option<String> {
    let combined = headers
        .get_all("content-encoding")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
        .to_lowercase();
    if split_codings(&combined).is_empty() {
        return None;
    }
    Some(combined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn decompress_body_deflate_handles_zlib_wrapped_per_rfc9110() {
        // RFC 9110 规范的 deflate = zlib 包裹格式（合规来源发的就是这个）
        let payload = br#"{"ok":true}"#;
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, payload).unwrap();
        let compressed = encoder.finish().unwrap();

        let decompressed = decompress_body("deflate", &compressed).unwrap().unwrap();
        assert_eq!(decompressed, payload);
    }

    #[test]
    fn decompress_body_deflate_falls_back_to_raw_stream() {
        // 部分来源违规发 raw deflate 流，保持兼容
        let payload = br#"{"ok":true}"#;
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, payload).unwrap();
        let compressed = encoder.finish().unwrap();

        let decompressed = decompress_body("deflate", &compressed).unwrap().unwrap();
        assert_eq!(decompressed, payload);
    }

    #[test]
    fn decompress_body_zstd_roundtrip() {
        // Codex 登录态发的就是 zstd 压缩请求体
        let payload = br#"{"hello":"world","n":42}"#;
        let compressed = zstd::stream::encode_all(std::io::Cursor::new(&payload[..]), 0).unwrap();
        let decompressed = decompress_body("zstd", &compressed).unwrap().unwrap();
        assert_eq!(decompressed, payload);
    }

    #[test]
    fn decompress_body_stacked_gzip_then_zstd_decodes_in_reverse() {
        // Content-Encoding: gzip, zstd 表示先 gzip 后 zstd，解压须反向（先 zstd 后 gzip）
        let payload = br#"{"stacked":true}"#;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, payload).unwrap();
        let gzipped = gz.finish().unwrap();
        let stacked = zstd::stream::encode_all(std::io::Cursor::new(&gzipped[..]), 0).unwrap();

        let decompressed = decompress_body("gzip, zstd", &stacked).unwrap().unwrap();
        assert_eq!(decompressed, payload);
    }

    #[test]
    fn decompress_body_stacked_with_unsupported_returns_none() {
        // 堆叠里只要有一个不支持，就整体保头透传
        let result = decompress_body("snappy, zstd", b"\x00\x01\x02\x03").unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn decompress_body_unknown_encoding_returns_none_to_keep_headers() {
        // 未知编码必须返回 None（而非伪装成"已解码"），否则 content-encoding
        // 头被剥掉，下游诊断会把压缩字节误报成明文
        let result = decompress_body("snappy", b"\x00\x01\x02\x03").unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn is_supported_content_encoding_matches_decompressable() {
        for enc in [
            "gzip",
            "x-gzip",
            "deflate",
            "br",
            "zstd",
            "zst",
            "gzip, zstd",
        ] {
            assert!(is_supported_content_encoding(enc), "{enc} 应受支持");
        }
        for enc in ["identity", "snappy", "compress", "", "gzip, snappy"] {
            assert!(!is_supported_content_encoding(enc), "{enc} 不应受支持");
        }
    }

    #[test]
    fn get_content_encoding_combines_repeated_headers() {
        // 重复的 content-encoding 头等同逗号拼接，须用 get_all 合并
        let mut headers = HeaderMap::new();
        headers.append("content-encoding", HeaderValue::from_static("gzip"));
        headers.append("content-encoding", HeaderValue::from_static("zstd"));
        assert_eq!(
            get_content_encoding(&headers).as_deref(),
            Some("gzip, zstd")
        );
    }

    const MIB: usize = 1024 * 1024;

    /// 4 MiB 的零字节：压缩后只有几 KB，解压上限设为 1 MiB 即构成"炸弹"。
    fn bomb_payload() -> Vec<u8> {
        vec![0u8; 4 * MIB]
    }

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut encoder, data).unwrap();
        encoder.finish().unwrap()
    }

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut encoder, data).unwrap();
        encoder.finish().unwrap()
    }

    fn raw_deflate(data: &[u8]) -> Vec<u8> {
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut encoder, data).unwrap();
        encoder.finish().unwrap()
    }

    fn brotli_compress(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut writer = brotli::CompressorWriter::new(&mut out, 4096, 9, 22);
            std::io::Write::write_all(&mut writer, data).unwrap();
        }
        out
    }

    fn zstd_compress(data: &[u8]) -> Vec<u8> {
        zstd::stream::encode_all(std::io::Cursor::new(data), 3).unwrap()
    }

    fn assert_limit_error(result: Result<Option<Vec<u8>>, std::io::Error>, limit: usize) {
        let err = result.expect_err("bomb must be rejected");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(
            DecompressLimitExceeded::from_io_error(&err),
            Some(&DecompressLimitExceeded { limit }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn gzip_bomb_is_rejected() {
        let compressed = gzip(&bomb_payload());
        assert!(compressed.len() < MIB);
        assert_limit_error(decompress_body_limited("gzip", &compressed, MIB), MIB);
        assert_limit_error(decompress_body_limited("x-gzip", &compressed, MIB), MIB);
    }

    #[test]
    fn deflate_zlib_bomb_is_rejected_without_raw_retry() {
        let compressed = zlib(&bomb_payload());
        // zlib 超限必须直接返回哨兵错误；如果回退到 raw deflate，raw 解码器会在
        // zlib 头上报一个普通的格式错误，哨兵就丢了。
        assert_limit_error(decompress_body_limited("deflate", &compressed, MIB), MIB);
    }

    #[test]
    fn raw_deflate_bomb_is_rejected() {
        let compressed = raw_deflate(&bomb_payload());
        assert_limit_error(decompress_body_limited("deflate", &compressed, MIB), MIB);
    }

    #[test]
    fn brotli_bomb_is_rejected() {
        let compressed = brotli_compress(&bomb_payload());
        assert_limit_error(decompress_body_limited("br", &compressed, MIB), MIB);
    }

    #[test]
    fn zstd_bomb_is_rejected() {
        let compressed = zstd_compress(&bomb_payload());
        assert_limit_error(decompress_body_limited("zstd", &compressed, MIB), MIB);
        assert_limit_error(decompress_body_limited("zst", &compressed, MIB), MIB);
    }

    #[test]
    fn within_limit_roundtrips() {
        // 恰好等于上限也必须成功
        let payload: Vec<u8> = (0..MIB).map(|i| (i % 251) as u8).collect();
        let cases: [(&str, Vec<u8>); 5] = [
            ("gzip", gzip(&payload)),
            ("deflate", zlib(&payload)),
            ("deflate", raw_deflate(&payload)),
            ("br", brotli_compress(&payload)),
            ("zstd", zstd_compress(&payload)),
        ];
        for (encoding, compressed) in cases {
            let decompressed = decompress_body_limited(encoding, &compressed, MIB)
                .unwrap_or_else(|e| panic!("{encoding}: {e}"))
                .unwrap();
            assert_eq!(decompressed, payload, "{encoding}");
        }
    }

    #[test]
    fn zstd_multi_frame_still_decodes_fully() {
        let mut compressed = zstd_compress(br#"{"a":"#);
        compressed.extend(zstd_compress(br#"1}"#));
        let decompressed = decompress_body("zstd", &compressed).unwrap().unwrap();
        assert_eq!(decompressed, br#"{"a":1}"#);
    }

    #[test]
    fn corrupt_payloads_still_error_without_sentinel() {
        for encoding in ["gzip", "deflate", "br", "zstd"] {
            let err = decompress_body_limited(encoding, b"definitely not compressed", MIB)
                .expect_err(encoding);
            assert!(
                DecompressLimitExceeded::from_io_error(&err).is_none(),
                "{encoding}: {err}"
            );
        }
    }

    #[test]
    fn stacked_encoding_limit_applies_per_stage() {
        // gzip, zstd：先解 zstd（输出只是几 KB 的 gzip 数据，未超限），
        // 再解 gzip（4 MiB，超限）——上限对每一层分别生效。
        let stacked = zstd_compress(&gzip(&bomb_payload()));
        assert_limit_error(decompress_body_limited("gzip, zstd", &stacked, MIB), MIB);

        // 每层都在上限内时，堆叠编码照常还原。
        let payload = vec![7u8; MIB / 2];
        let stacked = zstd_compress(&gzip(&payload));
        let decompressed = decompress_body_limited("gzip, zstd", &stacked, MIB)
            .unwrap()
            .unwrap();
        assert_eq!(decompressed, payload);
    }

    #[test]
    fn decompress_body_uses_the_default_limit() {
        assert_eq!(MAX_DECOMPRESSED_BYTES, 256 * MIB);
        let payload = br#"{"ok":true}"#;
        let decompressed = decompress_body("gzip", &gzip(payload)).unwrap().unwrap();
        assert_eq!(decompressed, payload);
    }

    #[test]
    fn get_content_encoding_ignores_identity_only() {
        let mut headers = HeaderMap::new();
        headers.append("content-encoding", HeaderValue::from_static("identity"));
        assert_eq!(get_content_encoding(&headers), None);
    }
}
