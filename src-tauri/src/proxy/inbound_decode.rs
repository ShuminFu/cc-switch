//! Compressed JSON request bodies, decoded as a stream (CA-14).
//!
//! Codex Desktop sends `zstd` request bodies when signed in, and other
//! clients may send `gzip` or `br`. Before CA-14 the Codex handlers read the
//! body with `collect().to_bytes()`, decompressed it into a second buffer and
//! parsed that with `serde_json::from_slice`, so a 50 MB request peaked at
//! ~3x the body before anything was forwarded.
//!
//! Now the compressed frames are fed through a streaming decoder whose
//! output is cut into 256 KB frames; each compressed frame is dropped as
//! soon as the decoder has read it. The decoded frames go into the same
//! frame parser the Claude and Gemini handlers use
//! ([`super::inbound_json::parse_frames`]), which drops them while it
//! builds the parsed value. An uncompressed body goes straight to
//! [`super::inbound_json::read_required_json_body`].
//!
//! `deflate` keeps the buffered path: RFC 9110 says zlib-wrapped, but some
//! clients send a raw stream, and telling them apart needs a failed zlib
//! decode first (rare for request bodies; see `content_encoding.rs`).

use std::collections::VecDeque;
use std::io::Read;

use axum::http::HeaderMap;
use bytes::Bytes;
use http_body_util::BodyExt;
use serde_json::Value;

use super::content_encoding::{
    decompress_body, get_content_encoding, is_supported_content_encoding,
};
use super::inbound_json::{parse_frames, read_required_json_body};
use super::ProxyError;

/// Size of one decoded frame.
const DECODED_FRAME: usize = 256 * 1024;

/// `Read` over received frames that releases each frame once it is consumed.
struct FramesReader {
    frames: VecDeque<Bytes>,
}

impl Read for FramesReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while let Some(front) = self.frames.front_mut() {
            if front.is_empty() {
                self.frames.pop_front();
                continue;
            }
            let n = buf.len().min(front.len());
            buf[..n].copy_from_slice(&front[..n]);
            if n == front.len() {
                self.frames.pop_front();
            } else {
                *front = front.slice(n..);
            }
            return Ok(n);
        }
        Ok(0)
    }
}

fn unsupported(encoding: &str) -> ProxyError {
    ProxyError::InvalidRequest(format!("Unsupported request content-encoding: {encoding}"))
}

fn decompress_error(encoding: &str, e: impl std::fmt::Display) -> ProxyError {
    log::warn!("[Codex] request body decompression failed ({encoding}): {e}");
    ProxyError::InvalidRequest(format!(
        "Failed to decompress request body ({encoding}): {e}"
    ))
}

/// Wrap `inner` in a streaming decoder for one coding (`None` = not streamed).
fn streaming_decoder(coding: &str, inner: Box<dyn Read>) -> std::io::Result<Option<Box<dyn Read>>> {
    Ok(Some(match coding {
        "gzip" | "x-gzip" => Box::new(flate2::read::GzDecoder::new(inner)),
        "br" => Box::new(brotli::Decompressor::new(inner, 64 * 1024)),
        "zstd" | "zst" => Box::new(zstd::stream::read::Decoder::new(inner)?),
        _ => return Ok(None),
    }))
}

/// Read `reader` to the end into frames of [`DECODED_FRAME`] bytes.
fn read_into_frames(mut reader: impl Read) -> std::io::Result<(Vec<Bytes>, usize)> {
    let mut frames = Vec::new();
    let mut total = 0usize;
    loop {
        let mut buf = vec![0u8; DECODED_FRAME];
        let mut filled = 0;
        while filled < buf.len() {
            match reader.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        if filled == 0 {
            break;
        }
        buf.truncate(filled);
        total += filled;
        frames.push(Bytes::from(buf));
        if filled < DECODED_FRAME {
            break;
        }
    }
    Ok((frames, total))
}

/// Decode compressed `frames` (`encoding` as in the request header, codings in
/// the order they were applied) into decoded frames.
pub(crate) fn decode_frames(
    encoding: &str,
    frames: Vec<Bytes>,
) -> Result<(Vec<Bytes>, usize), ProxyError> {
    let codings: Vec<&str> = encoding
        .split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty() && *c != "identity")
        .collect();
    let streamable = codings
        .iter()
        .all(|c| matches!(*c, "gzip" | "x-gzip" | "br" | "zstd" | "zst"));
    if !streamable {
        // Buffered fallback (deflate): same decoder as before CA-14.
        let raw = match frames.as_slice() {
            [single] => single.clone(),
            _ => Bytes::from(frames.concat()),
        };
        drop(frames);
        let decoded = match decompress_body(encoding, &raw) {
            Ok(Some(decoded)) => decoded,
            Ok(None) => return Err(unsupported(encoding)),
            Err(e) => return Err(decompress_error(encoding, e)),
        };
        drop(raw);
        let total = decoded.len();
        return Ok((vec![Bytes::from(decoded)], total));
    }
    let mut reader: Box<dyn Read> = Box::new(FramesReader {
        frames: frames.into(),
    });
    // RFC 9110 §8.4: the last coding applied is removed first.
    for coding in codings.iter().rev() {
        reader = match streaming_decoder(coding, reader) {
            Ok(Some(decoder)) => decoder,
            Ok(None) => return Err(unsupported(encoding)),
            Err(e) => return Err(decompress_error(encoding, e)),
        };
    }
    read_into_frames(reader).map_err(|e| decompress_error(encoding, e))
}

/// Read a Codex-style request body: decompress it as a stream when it carries
/// a `Content-Encoding` (and drop the entity headers that no longer apply),
/// then parse it from frames.
pub(crate) async fn read_json_body_decoding<B>(
    headers: &mut HeaderMap,
    body: B,
) -> Result<Value, ProxyError>
where
    B: http_body::Body<Data = Bytes> + Unpin,
    B::Error: std::fmt::Display,
{
    let Some(encoding) = get_content_encoding(headers) else {
        return read_required_json_body(body).await;
    };
    if !is_supported_content_encoding(&encoding) {
        return Err(unsupported(&encoding));
    }
    log::debug!("[Codex] decoding request body: content-encoding={encoding}");
    let mut body = body;
    let mut frames: Vec<Bytes> = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame =
            frame.map_err(|e| ProxyError::Internal(format!("Failed to read request body: {e}")))?;
        if let Ok(data) = frame.into_data() {
            if !data.is_empty() {
                frames.push(data);
            }
        }
    }
    let (decoded, total) = decode_frames(&encoding, frames)?;
    headers.remove(axum::http::header::CONTENT_ENCODING);
    headers.remove(axum::http::header::CONTENT_LENGTH);
    headers.remove(axum::http::header::TRANSFER_ENCODING);
    if total == 0 {
        return serde_json::from_slice(b"")
            .map_err(|e| ProxyError::InvalidRequest(format!("Failed to parse request body: {e}")));
    }
    parse_frames(decoded, total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use serde_json::json;
    use std::io::Write;

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    fn zstd(data: &[u8]) -> Vec<u8> {
        zstd::stream::encode_all(std::io::Cursor::new(data), 1).unwrap()
    }

    fn brotli(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut w = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
            w.write_all(data).unwrap();
        }
        out
    }

    fn deflate(data: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    fn frames(raw: &[u8], size: usize) -> Vec<Bytes> {
        raw.chunks(size).map(Bytes::copy_from_slice).collect()
    }

    fn sample(len: usize) -> (Value, Vec<u8>) {
        let doc = json!({
            "model": "gpt-test",
            "input": [{"role": "user", "content": "é\"中\n".repeat(len / 8)}],
            "stream": true,
        });
        let raw = serde_json::to_vec(&doc).unwrap();
        (doc, raw)
    }

    #[test]
    fn streamed_decoding_matches_buffered_decoding() {
        let (_, raw) = sample(3 * 1024 * 1024);
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("gzip", gzip(&raw)),
            ("zstd", zstd(&raw)),
            ("br", brotli(&raw)),
            ("deflate", deflate(&raw)),
            ("gzip, zstd", zstd(&gzip(&raw))),
        ];
        for (encoding, compressed) in cases {
            for size in [1, 1000, compressed.len()] {
                if size == 1 && compressed.len() > 200_000 {
                    continue;
                }
                let (decoded, total) = decode_frames(encoding, frames(&compressed, size)).unwrap();
                assert_eq!(total, raw.len(), "{encoding}");
                assert!(decoded.concat() == raw, "{encoding} frame {size}");
                if encoding != "deflate" {
                    assert!(decoded.iter().all(|f| f.len() <= DECODED_FRAME));
                }
            }
        }
    }

    #[test]
    fn corrupt_input_is_a_decompress_error() {
        let (_, raw) = sample(10_000);
        let mut bad = zstd(&raw);
        let mid = bad.len() / 2;
        bad.truncate(mid);
        let err = decode_frames("zstd", vec![Bytes::from(bad)]).unwrap_err();
        assert!(
            err.to_string()
                .contains("Failed to decompress request body (zstd)"),
            "{err}"
        );
        let err = decode_frames("gzip", vec![Bytes::from_static(b"not gzip")]).unwrap_err();
        assert!(err.to_string().contains("Failed to decompress"), "{err}");
    }

    #[tokio::test]
    async fn read_json_body_decoding_strips_entity_headers() {
        let (doc, raw) = sample(2 * 1024 * 1024);
        let compressed = zstd(&raw);
        let mut headers = HeaderMap::new();
        headers.insert("content-encoding", HeaderValue::from_static("zstd"));
        headers.insert(
            "content-length",
            HeaderValue::from_str(&compressed.len().to_string()).unwrap(),
        );
        let stream = futures::stream::iter(
            frames(&compressed, 8192)
                .into_iter()
                .map(|c| Ok::<_, std::io::Error>(http_body::Frame::data(c)))
                .collect::<Vec<_>>(),
        );
        let body = http_body_util::StreamBody::new(stream);
        let value = read_json_body_decoding(&mut headers, body).await.unwrap();
        assert_eq!(value, doc);
        assert!(headers.get("content-encoding").is_none());
        assert!(headers.get("content-length").is_none());

        // Plain body: headers untouched, parsed as before.
        let mut headers = HeaderMap::new();
        headers.insert("content-length", HeaderValue::from_static("7"));
        let body = http_body_util::Full::new(Bytes::from_static(b"{\"a\":1}"));
        let value = read_json_body_decoding(&mut headers, body).await.unwrap();
        assert_eq!(value, json!({"a": 1}));
        assert!(headers.get("content-length").is_some());

        // Unsupported coding is rejected before reading.
        let mut headers = HeaderMap::new();
        headers.insert("content-encoding", HeaderValue::from_static("compress"));
        let body = http_body_util::Full::new(Bytes::from_static(b"x"));
        let err = read_json_body_decoding(&mut headers, body)
            .await
            .unwrap_err();
        assert!(err
            .to_string()
            .contains("Unsupported request content-encoding"));
    }
}
