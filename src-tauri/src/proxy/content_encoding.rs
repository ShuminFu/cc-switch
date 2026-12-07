//! HTTP content-encoding 工具。
//!
//! reqwest 的自动解压已禁用（为了透传 accept-encoding），需要手动解压。
//! 请求侧（如 Codex Desktop 在登录态发压缩请求体）与响应侧（上游压缩响应体）
//! 共用同一套解压逻辑。

use axum::http::header::HeaderMap;
use std::io::Read;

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

/// 解压失败原因。
#[derive(Debug)]
pub(crate) enum DecodeError {
    /// 压缩数据损坏、截断等解码错误
    Io(std::io::Error),
    /// 解压产出超过调用方给定的上限（解压炸弹防护）
    TooLarge,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Io(e) => write!(f, "{e}"),
            DecodeError::TooLarge => f.write_str("decompressed size exceeds the limit"),
        }
    }
}

/// 读出 `reader` 至多 `limit` 字节的输出。`keep_partial` 为 true 时，解码出错仍
/// 返回已解出的非空前缀（read_to_end 出错时已读出的字节仍留在缓冲区中）。
fn read_up_to(reader: &mut dyn Read, limit: u64, keep_partial: bool) -> std::io::Result<Vec<u8>> {
    let mut decoded = Vec::new();
    match reader.take(limit).read_to_end(&mut decoded) {
        Ok(_) => Ok(decoded),
        Err(_) if keep_partial && !decoded.is_empty() => Ok(decoded),
        Err(e) => Err(e),
    }
}

/// 流式解压单个 content-coding，最多产出 `limit` 字节（输出有界，压缩炸弹不会
/// 先膨胀成巨大缓冲）。未知编码返回 `Ok(None)`。
fn decompress_single(
    coding: &str,
    body: &[u8],
    limit: u64,
    keep_partial: bool,
) -> std::io::Result<Option<Vec<u8>>> {
    let read = |reader: &mut dyn Read| read_up_to(reader, limit, keep_partial);
    let decoded = match coding {
        "gzip" | "x-gzip" => read(&mut flate2::read::GzDecoder::new(body))?,
        // RFC 9110: deflate 指 zlib 包裹格式；但部分上游 / 客户端发 raw deflate 流。
        // 先按规范尝试 zlib，失败再回退 raw —— 否则合规来源必然解压失败，
        // 原始压缩字节会被 fail-open 透传给 JSON 解析（#2234 形态 C 之一）。
        "deflate" => match read(&mut flate2::read::ZlibDecoder::new(body)) {
            Ok(decoded) => decoded,
            Err(zlib_err) => {
                log::debug!("deflate 按 zlib 解压失败（{zlib_err}），回退 raw deflate");
                read(&mut flate2::read::DeflateDecoder::new(body))?
            }
        },
        "br" => read(&mut brotli::Decompressor::new(body, 4096))?,
        // Codex 登录态对请求体启用 zstd（Compression::Zstd）；上游也可能 zstd 压缩响应。
        "zstd" | "zst" => read(&mut zstd::stream::read::Decoder::new(body)?)?,
        _ => return Ok(None),
    };
    Ok(Some(decoded))
}

/// 根据 content-encoding 解压 body 字节，支持堆叠编码（如 `gzip, zstd`），
/// 每一级解压产出都不得超过 `max_out` 字节，超出返回 [`DecodeError::TooLarge`]。
///
/// RFC 9110 §8.4：codings 按**应用顺序**列出，故解压须**反向**（最后应用的先解）。
/// 返回 `Ok(None)` 表示存在不受支持的编码、原样透传——此时调用方必须保留
/// content-encoding 头，否则下游（诊断 / 客户端）会把压缩字节误当明文。
pub(crate) fn decompress_body_with_limit(
    content_encoding: &str,
    body: &[u8],
    max_out: usize,
) -> Result<Option<Vec<u8>>, DecodeError> {
    let codings = split_codings(content_encoding);
    if codings.is_empty() {
        return Ok(None);
    }
    // 任一 coding 不支持就整体放弃解压、保头透传，避免半解码的脏数据。
    if !codings.iter().all(|c| is_single_supported(c)) {
        log::warn!("不支持的 content-encoding: {content_encoding}，跳过解压");
        return Ok(None);
    }

    // 多读 1 字节，用于区分"恰好 max_out"与"超出上限"
    let limit = (max_out as u64).saturating_add(1);
    // 反向解码：列表末尾是最后应用的编码，须最先解。
    let mut data: Option<Vec<u8>> = None;
    for coding in codings.iter().rev() {
        let input = data.as_deref().unwrap_or(body);
        match decompress_single(coding, input, limit, false).map_err(DecodeError::Io)? {
            Some(decompressed) if decompressed.len() > max_out => {
                return Err(DecodeError::TooLarge)
            }
            Some(decompressed) => data = Some(decompressed),
            // 上面 is_single_supported 已校验，理论不会发生；防御性兜底。
            None => return Ok(None),
        }
    }
    Ok(data)
}

/// 解压 body 并最多产出 `max` 字节明文（输出有界，小压缩体不会膨胀成巨大缓冲）。
///
/// 单一 coding 流式解码；堆叠编码把各级解码器串成一条流水线，只按需拉取产出前
/// `max` 字节所需的数据，中间结果不会整体展开。`allow_partial` 为 true（压缩体本身
/// 已被截断）时，解码出错仍返回已解出的非空前缀。不支持的编码或解码失败返回
/// `None`——调用方不得把仍处于压缩态的字节当明文使用。
pub(crate) fn decompress_body_prefix(
    content_encoding: &str,
    body: &[u8],
    max: usize,
    allow_partial: bool,
) -> Option<Vec<u8>> {
    let codings = split_codings(content_encoding);
    if codings.is_empty() || !codings.iter().all(|c| is_single_supported(c)) {
        return None;
    }
    if let [coding] = codings.as_slice() {
        return decompress_single(coding, body, max as u64, allow_partial)
            .ok()
            .flatten();
    }

    // 反向串联：列表末尾是最后应用的编码，最先解，故处于流水线最内层。
    let mut reader: Box<dyn Read + '_> = Box::new(body);
    for coding in codings.iter().rev() {
        reader = streaming_decoder(coding, reader).ok()?;
    }
    read_up_to(&mut reader, max as u64, allow_partial).ok()
}

/// 以 `inner` 为输入构造单个 coding 的流式解码器（仅用于堆叠编码流水线）。
///
/// deflate 无法像 [`decompress_single`] 那样"zlib 失败再从头按 raw 重解"，改为
/// 嗅探 RFC 1950 头部决定按 zlib 还是 raw deflate 解码。
fn streaming_decoder<'a>(
    coding: &str,
    inner: Box<dyn Read + 'a>,
) -> std::io::Result<Box<dyn Read + 'a>> {
    use std::io::BufRead;

    Ok(match coding {
        "gzip" | "x-gzip" => Box::new(flate2::read::GzDecoder::new(inner)),
        "deflate" => {
            let mut buffered = std::io::BufReader::new(inner);
            if has_zlib_header(buffered.fill_buf()?) {
                Box::new(flate2::bufread::ZlibDecoder::new(buffered))
            } else {
                Box::new(flate2::bufread::DeflateDecoder::new(buffered))
            }
        }
        "br" => Box::new(brotli::Decompressor::new(inner, 4096)),
        "zstd" | "zst" => Box::new(zstd::stream::read::Decoder::new(inner)?),
        other => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("unsupported content-coding: {other}"),
            ))
        }
    })
}

/// RFC 1950 zlib 头：CM=8（deflate）、CINFO<=7，且 CMF*256+FLG 是 31 的倍数。
fn has_zlib_header(prefix: &[u8]) -> bool {
    match prefix {
        [cmf, flg, ..] => {
            cmf & 0x0f == 8 && cmf >> 4 <= 7 && u16::from_be_bytes([*cmf, *flg]) % 31 == 0
        }
        _ => false,
    }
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
/// 返回值可能含多个逗号分隔的 coding，交由 [`decompress_body_with_limit`] 反向解码。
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

    fn decompress_body(
        content_encoding: &str,
        body: &[u8],
    ) -> Result<Option<Vec<u8>>, DecodeError> {
        decompress_body_with_limit(content_encoding, body, usize::MAX)
    }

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

    fn compress(coding: &str, payload: &[u8]) -> Vec<u8> {
        use std::io::Write;
        match coding {
            "gzip" => {
                let mut encoder =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
                encoder.write_all(payload).unwrap();
                encoder.finish().unwrap()
            }
            "deflate" => {
                let mut encoder =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                encoder.write_all(payload).unwrap();
                encoder.finish().unwrap()
            }
            "br" => {
                let mut compressed = Vec::new();
                {
                    let mut encoder = brotli::CompressorWriter::new(&mut compressed, 4096, 5, 22);
                    encoder.write_all(payload).unwrap();
                }
                compressed
            }
            "zstd" => zstd::stream::encode_all(payload, 0).unwrap(),
            other => panic!("unexpected coding {other}"),
        }
    }

    #[test]
    fn decompress_body_prefix_caps_output_for_every_coding() {
        let payload = "0123456789".repeat(1_000);
        for coding in ["gzip", "deflate", "br", "zstd"] {
            let compressed = compress(coding, payload.as_bytes());
            assert_eq!(
                decompress_body_prefix(coding, &compressed, 64, false).as_deref(),
                Some(&payload.as_bytes()[..64]),
                "{coding}"
            );
            assert_eq!(
                decompress_body_prefix(coding, &compressed, usize::MAX, false).as_deref(),
                Some(payload.as_bytes()),
                "{coding}"
            );
        }
    }

    #[test]
    fn decompress_body_prefix_keeps_decoded_prefix_of_truncated_stream_only_when_allowed() {
        // zstd only emits whole blocks (up to 128 KiB of plaintext), so the payload
        // spans several blocks and the cut keeps at least the first one.
        let payload: String = (0..60_000).map(|n| format!("{n},")).collect();
        for coding in ["gzip", "deflate", "br", "zstd"] {
            let compressed = compress(coding, payload.as_bytes());
            let cut = &compressed[..compressed.len() * 3 / 4];

            let prefix = decompress_body_prefix(coding, cut, usize::MAX, true)
                .unwrap_or_else(|| panic!("{coding}: no prefix"));
            assert!(!prefix.is_empty(), "{coding}");
            assert!(payload.as_bytes().starts_with(&prefix), "{coding}");

            // flate2's zlib/raw deflate readers report a cut-off stream as a clean
            // EOF, so only the codings with an end-of-stream check can tell.
            if coding != "deflate" {
                assert_eq!(
                    decompress_body_prefix(coding, cut, usize::MAX, false).map(|p| p.len()),
                    None,
                    "{coding}"
                );
            }
        }
    }

    #[test]
    fn decompress_body_prefix_rejects_unsupported_and_corrupt_bodies() {
        assert_eq!(
            decompress_body_prefix("compress", b"\x1f\x9d\x90", 64, true),
            None
        );
        assert_eq!(
            decompress_body_prefix("gzip", b"plain text", 64, true),
            None
        );
        assert_eq!(
            decompress_body_prefix("snappy, zstd", b"\x00\x01", 64, true),
            None
        );
    }

    #[test]
    fn decompress_body_prefix_decodes_stacked_codings() {
        let payload = br#"{"stacked":true}"#;
        let stacked = compress("zstd", &compress("gzip", payload));
        assert_eq!(
            decompress_body_prefix("gzip, zstd", &stacked, 8, false).as_deref(),
            Some(&payload[..8])
        );
    }

    const MIB: usize = 1024 * 1024;

    /// `len` zero bytes compressed with `coding`, streamed through the encoder so
    /// the plaintext is never materialized.
    fn zero_bomb(coding: &str, len: usize) -> Vec<u8> {
        use std::io::Write;
        fn write_zeros(writer: &mut dyn Write, len: usize) {
            let chunk = vec![0u8; MIB];
            let mut left = len;
            while left > 0 {
                let n = left.min(chunk.len());
                writer.write_all(&chunk[..n]).unwrap();
                left -= n;
            }
        }
        match coding {
            "gzip" => {
                let mut encoder =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
                write_zeros(&mut encoder, len);
                encoder.finish().unwrap()
            }
            "deflate" => {
                let mut encoder =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
                write_zeros(&mut encoder, len);
                encoder.finish().unwrap()
            }
            "br" => {
                let mut compressed = Vec::new();
                {
                    let mut encoder = brotli::CompressorWriter::new(&mut compressed, 4096, 1, 22);
                    write_zeros(&mut encoder, len);
                }
                compressed
            }
            "zstd" => {
                let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 1).unwrap();
                write_zeros(&mut encoder, len);
                encoder.finish().unwrap()
            }
            other => panic!("unexpected coding {other}"),
        }
    }

    #[test]
    fn decompress_body_with_limit_rejects_zero_bombs() {
        for coding in ["gzip", "deflate", "br", "zstd"] {
            let bomb = zero_bomb(coding, 64 * MIB);
            assert!(bomb.len() < MIB, "{coding}: bomb is {} bytes", bomb.len());
            assert!(
                matches!(
                    decompress_body_with_limit(coding, &bomb, MIB),
                    Err(DecodeError::TooLarge)
                ),
                "{coding}"
            );
        }
    }

    #[test]
    fn decompress_body_with_limit_accepts_output_of_exactly_max_out() {
        let payload = "0123456789".repeat(100);
        for coding in ["gzip", "deflate", "br", "zstd"] {
            let compressed = compress(coding, payload.as_bytes());
            assert_eq!(
                decompress_body_with_limit(coding, &compressed, payload.len())
                    .unwrap()
                    .as_deref(),
                Some(payload.as_bytes()),
                "{coding}"
            );
            assert!(
                matches!(
                    decompress_body_with_limit(coding, &compressed, payload.len() - 1),
                    Err(DecodeError::TooLarge)
                ),
                "{coding}"
            );
        }
    }

    #[test]
    fn decompress_body_with_limit_bounds_stacked_codings() {
        let payload = br#"{"stacked":true}"#;
        let stacked = compress("zstd", &compress("gzip", payload));
        assert_eq!(
            decompress_body_with_limit("gzip, zstd", &stacked, MIB)
                .unwrap()
                .as_deref(),
            Some(&payload[..])
        );

        let bomb = compress("zstd", &zero_bomb("gzip", 64 * MIB));
        assert!(matches!(
            decompress_body_with_limit("gzip, zstd", &bomb, MIB),
            Err(DecodeError::TooLarge)
        ));
    }

    #[test]
    fn decompress_body_with_limit_skips_unsupported_codings() {
        for encoding in ["snappy", "gzip, snappy", "identity", ""] {
            assert!(
                matches!(
                    decompress_body_with_limit(encoding, b"\x00\x01\x02", MIB),
                    Ok(None)
                ),
                "{encoding}"
            );
        }
    }

    #[test]
    fn decompress_body_with_limit_reports_corrupt_input() {
        assert!(matches!(
            decompress_body_with_limit("gzip", b"plain text", MIB),
            Err(DecodeError::Io(_))
        ));
    }

    #[test]
    fn decompress_body_prefix_bounds_stacked_bombs() {
        let bomb = compress("zstd", &zero_bomb("gzip", 64 * MIB));
        let prefix = decompress_body_prefix("gzip, zstd", &bomb, 4096, false).expect("prefix");
        assert_eq!(prefix, vec![0u8; 4096]);

        let bomb = compress("br", &zero_bomb("zstd", 64 * MIB));
        let prefix = decompress_body_prefix("zstd, br", &bomb, 64, false).expect("prefix");
        assert_eq!(prefix, vec![0u8; 64]);
    }

    #[test]
    fn decompress_body_prefix_stacked_deflate_accepts_zlib_and_raw_streams() {
        use std::io::Write;
        let payload = br#"{"stacked":"deflate"}"#;
        let mut raw =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        raw.write_all(payload).unwrap();
        let raw = raw.finish().unwrap();

        for inner in [compress("deflate", payload), raw] {
            let stacked = compress("zstd", &inner);
            assert_eq!(
                decompress_body_prefix("deflate, zstd", &stacked, 1024, false).as_deref(),
                Some(&payload[..])
            );
        }
    }

    #[test]
    fn decompress_body_prefix_keeps_prefix_of_truncated_stacked_stream_only_when_allowed() {
        // zstd only emits whole blocks (up to 128 KiB of plaintext), so it is the
        // inner coding and the poorly compressible payload spans many of its blocks.
        let payload: String = (0..100_000u64)
            .map(|n| format!("{:x},", n.wrapping_mul(0x9E37_79B9_7F4A_7C15)))
            .collect();
        let stacked = compress("gzip", &compress("zstd", payload.as_bytes()));
        let cut = &stacked[..stacked.len() * 3 / 4];
        let prefix = decompress_body_prefix("zstd, gzip", cut, usize::MAX, true).expect("prefix");
        assert!(!prefix.is_empty());
        assert!(payload.as_bytes().starts_with(&prefix));
        assert_eq!(
            decompress_body_prefix("zstd, gzip", cut, usize::MAX, false),
            None
        );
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

    #[test]
    fn get_content_encoding_ignores_identity_only() {
        let mut headers = HeaderMap::new();
        headers.append("content-encoding", HeaderValue::from_static("identity"));
        assert_eq!(get_content_encoding(&headers), None);
    }
}
