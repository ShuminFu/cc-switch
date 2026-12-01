//! Reading a JSON request body without holding it twice (NX-01).
//!
//! `collect().to_bytes()` + `serde_json::from_slice` keeps the raw body and
//! the parsed [`Value`] alive at the same time (and `to_bytes` itself copies
//! the received frames into one buffer), so a 50 MB request peaked at 2x
//! before the proxy did anything with it.
//!
//! Large bodies are therefore parsed from the received frames in two passes:
//!
//! 1. A scan finds long string *values* (the bulk of any large request:
//!    message text, tool results, base64 images) that are plain to decode
//!    (valid escapes, no raw control characters).
//! 2. The frames are consumed in order and dropped as soon as they are read:
//!    everything outside those strings is copied into a small "skeleton"
//!    document in which each long string is replaced by a unique placeholder,
//!    and each long string is decoded into its own `String`, grown in steps.
//!
//! serde_json then parses the skeleton (so structure, numbers, short strings
//! and every syntax error are handled by serde_json itself) and the
//! placeholders are swapped for the decoded strings. The result is identical
//! to `serde_json::from_slice` on the whole body.

use bytes::Bytes;
use http_body_util::BodyExt;
use serde_json::Value;

use super::ProxyError;

/// Bodies below this size are parsed with `serde_json::from_slice` directly.
const LARGE_BODY: usize = 1024 * 1024;

/// String values at least this long (raw, in bytes) are decoded outside the
/// skeleton.
const LONG_STRING: usize = 64 * 1024;

/// Growth step of a decoded long string.
const GROW_STEP: usize = 4 * 1024 * 1024;

const PLACEHOLDER_PREFIX: &str = "\u{0}ccs-nx01-";

fn read_error(e: impl std::fmt::Display) -> ProxyError {
    ProxyError::Internal(format!("Failed to read request body: {e}"))
}

fn parse_error(e: impl std::fmt::Display) -> ProxyError {
    ProxyError::InvalidRequest(format!("Failed to parse request body: {e}"))
}

/// Read a request body and parse it as JSON. An empty body yields `None`.
pub(crate) async fn read_json_body<B>(body: B) -> Result<Option<Value>, ProxyError>
where
    B: http_body::Body<Data = Bytes> + Unpin,
    B::Error: std::fmt::Display,
{
    let mut body = body;
    let mut frames: Vec<Bytes> = Vec::new();
    let mut total = 0usize;
    while let Some(frame) = body.frame().await {
        if let Ok(data) = frame.map_err(read_error)?.into_data() {
            if !data.is_empty() {
                total += data.len();
                frames.push(data);
            }
        }
    }
    if total == 0 {
        return Ok(None);
    }
    parse_frames(frames, total).map(Some)
}

/// Like [`read_json_body`], but an empty body is the same parse error
/// `serde_json::from_slice` reports for it.
pub(crate) async fn read_required_json_body<B>(body: B) -> Result<Value, ProxyError>
where
    B: http_body::Body<Data = Bytes> + Unpin,
    B::Error: std::fmt::Display,
{
    match read_json_body(body).await? {
        Some(value) => Ok(value),
        None => serde_json::from_slice(b"").map_err(parse_error),
    }
}

/// Parse a JSON document received as `frames` (`total` bytes in all).
pub(crate) fn parse_frames(frames: Vec<Bytes>, total: usize) -> Result<Value, ProxyError> {
    if total < LARGE_BODY {
        return match frames.as_slice() {
            [single] => serde_json::from_slice(single).map_err(parse_error),
            _ => serde_json::from_slice(&frames.concat()).map_err(parse_error),
        };
    }
    let spans = find_long_strings(&frames);
    if spans.is_empty() {
        return serde_json::from_slice(&frames.concat()).map_err(parse_error);
    }
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let (skeleton, strings) = split_frames(frames, total, &spans, &nonce)?;
    let mut value: Value = serde_json::from_slice(&skeleton).map_err(parse_error)?;
    drop(skeleton);
    let mut strings: Vec<Option<String>> = strings.into_iter().map(Some).collect();
    restore_long_strings(
        &mut value,
        &format!("{PLACEHOLDER_PREFIX}{nonce}-"),
        &mut strings,
    );
    Ok(value)
}

/// A long string value: raw content in `start..end` (between the quotes).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    start: usize,
    end: usize,
    escaped: bool,
}

fn is_high_surrogate(unit: u32) -> bool {
    (0xD800..=0xDBFF).contains(&unit)
}

fn is_low_surrogate(unit: u32) -> bool {
    (0xDC00..=0xDFFF).contains(&unit)
}

/// Pass 1: locate long string values whose escapes are all well formed.
fn find_long_strings(frames: &[Bytes]) -> Vec<Span> {
    enum State {
        Outside,
        /// After a candidate string: whitespace until we know it is not a key.
        AfterString(Span),
        InString,
        Escape,
        Hex(u8, u32),
    }

    let mut spans = Vec::new();
    let mut state = State::Outside;
    let mut start = 0;
    let mut escaped = false;
    let mut plain = true;
    // A leading surrogate waiting for its trailing half.
    let mut pending_high = false;
    let mut pos = 0usize;

    for frame in frames {
        for &b in frame.iter() {
            loop {
                match state {
                    State::AfterString(span) => match b {
                        b' ' | b'\t' | b'\n' | b'\r' => break,
                        b':' => {
                            state = State::Outside;
                            continue;
                        }
                        _ => {
                            spans.push(span);
                            state = State::Outside;
                            continue;
                        }
                    },
                    State::Outside => {
                        if b == b'"' {
                            state = State::InString;
                            start = pos + 1;
                            escaped = false;
                            plain = true;
                            pending_high = false;
                        }
                    }
                    State::InString => match b {
                        b'"' => {
                            if pending_high {
                                plain = false;
                            }
                            state = if plain && pos - start >= LONG_STRING {
                                State::AfterString(Span {
                                    start,
                                    end: pos,
                                    escaped,
                                })
                            } else {
                                State::Outside
                            };
                        }
                        b'\\' => {
                            escaped = true;
                            state = State::Escape;
                        }
                        _ => {
                            if b < 0x20 || pending_high {
                                plain = false;
                                pending_high = false;
                            }
                        }
                    },
                    State::Escape => {
                        if b == b'u' {
                            state = State::Hex(0, 0);
                        } else {
                            if !matches!(b, b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't')
                                || pending_high
                            {
                                plain = false;
                                pending_high = false;
                            }
                            state = State::InString;
                        }
                    }
                    State::Hex(n, unit) => {
                        let Some(digit) = (b as char).to_digit(16) else {
                            // Malformed: leave the string to serde_json, and
                            // re-read this byte as string content.
                            plain = false;
                            pending_high = false;
                            state = State::InString;
                            continue;
                        };
                        let unit = unit << 4 | digit;
                        if n < 3 {
                            state = State::Hex(n + 1, unit);
                        } else {
                            if pending_high {
                                pending_high = false;
                                if !is_low_surrogate(unit) {
                                    plain = false;
                                }
                            } else if is_high_surrogate(unit) {
                                pending_high = true;
                            } else if is_low_surrogate(unit) {
                                plain = false;
                            }
                            state = State::InString;
                        }
                    }
                }
                break;
            }
            pos += 1;
        }
    }
    if let State::AfterString(span) = state {
        spans.push(span);
    }
    spans
}

/// Decodes the escapes of a (pass-1 validated) string incrementally.
#[derive(Default)]
struct Unescaper {
    state: UnescapeState,
    high: Option<u32>,
}

#[derive(Default)]
enum UnescapeState {
    #[default]
    Normal,
    Escape,
    Hex(u8, u32),
}

impl Unescaper {
    fn push(&mut self, input: &[u8], out: &mut Vec<u8>) {
        let mut i = 0;
        while i < input.len() {
            match self.state {
                UnescapeState::Normal => {
                    let run = input[i..]
                        .iter()
                        .position(|&b| b == b'\\')
                        .unwrap_or(input.len() - i);
                    out.extend_from_slice(&input[i..i + run]);
                    i += run;
                    if i < input.len() {
                        self.state = UnescapeState::Escape;
                        i += 1;
                    }
                }
                UnescapeState::Escape => {
                    let b = input[i];
                    i += 1;
                    let byte = match b {
                        b'b' => 0x08,
                        b'f' => 0x0c,
                        b'n' => b'\n',
                        b'r' => b'\r',
                        b't' => b'\t',
                        b'u' => {
                            self.state = UnescapeState::Hex(0, 0);
                            continue;
                        }
                        other => other, // '"', '\\', '/'
                    };
                    out.push(byte);
                    self.state = UnescapeState::Normal;
                }
                UnescapeState::Hex(n, unit) => {
                    let digit = (input[i] as char).to_digit(16).unwrap_or(0);
                    i += 1;
                    let unit = unit << 4 | digit;
                    if n < 3 {
                        self.state = UnescapeState::Hex(n + 1, unit);
                        continue;
                    }
                    self.state = UnescapeState::Normal;
                    let code = match self.high.take() {
                        Some(high) => 0x10000 + ((high - 0xD800) << 10) + (unit - 0xDC00),
                        None if is_high_surrogate(unit) => {
                            self.high = Some(unit);
                            continue;
                        }
                        None => unit,
                    };
                    let ch = char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
                    let mut utf8 = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut utf8).as_bytes());
                }
            }
        }
    }
}

/// Pass 2: consume the frames into a skeleton document plus decoded strings.
fn split_frames(
    frames: Vec<Bytes>,
    total: usize,
    spans: &[Span],
    nonce: &str,
) -> Result<(Vec<u8>, Vec<String>), ProxyError> {
    let long_bytes: usize = spans.iter().map(|s| s.end - s.start).sum();
    let placeholder_len = 6 + PLACEHOLDER_PREFIX.len() + nonce.len() + 12;
    let mut skeleton = Vec::with_capacity(total - long_bytes + spans.len() * placeholder_len);
    let mut strings: Vec<String> = Vec::with_capacity(spans.len());
    let mut current: Option<(Vec<u8>, Unescaper)> = None;
    let mut next_span = 0;
    let mut pos = 0usize;

    let finish = |buf: Vec<u8>, strings: &mut Vec<String>| -> Result<(), ProxyError> {
        let s = String::from_utf8(buf)
            .map_err(|_| parse_error("invalid unicode code point in a string value"))?;
        strings.push(s);
        Ok(())
    };

    for frame in frames {
        let frame_end = pos + frame.len();
        let mut at = pos;
        while at < frame_end {
            let local = &frame[at - pos..];
            if let Some((buf, unescaper)) = current.as_mut() {
                let span = spans[next_span];
                let take = (span.end - at).min(local.len());
                let piece = &local[..take];
                // Decoding never outgrows its input, except for an escape
                // that started in the previous frame (at most 4 bytes).
                let span_len = span.end - span.start + 4;
                let needed = buf.len() + piece.len() + 4;
                if needed > buf.capacity() {
                    let want = needed
                        .max(buf.capacity() + GROW_STEP)
                        .min(span_len.max(needed));
                    buf.reserve_exact(want - buf.len());
                }
                if span.escaped {
                    unescaper.push(piece, buf);
                } else {
                    buf.extend_from_slice(piece);
                }
                at += take;
                if at == span.end {
                    let (buf, _) = current.take().expect("current string");
                    finish(buf, &mut strings)?;
                    next_span += 1;
                }
            } else {
                let until = spans
                    .get(next_span)
                    .map_or(frame_end, |span| span.start.min(frame_end));
                skeleton.extend_from_slice(&local[..until - at]);
                at = until;
                if spans.get(next_span).is_some_and(|span| span.start == at) {
                    let index = next_span;
                    skeleton.extend_from_slice(b"\\u0000");
                    skeleton.extend_from_slice(&PLACEHOLDER_PREFIX.as_bytes()[1..]);
                    skeleton.extend_from_slice(nonce.as_bytes());
                    skeleton.extend_from_slice(format!("-{index}").as_bytes());
                    current = Some((Vec::new(), Unescaper::default()));
                    // An empty span cannot happen (LONG_STRING > 0).
                }
            }
        }
        pos = frame_end;
        // `frame` is dropped here: the raw bytes are released as we go.
    }
    if current.is_some() {
        return Err(parse_error("EOF while parsing a string"));
    }
    Ok((skeleton, strings))
}

/// Swap placeholders back for the decoded strings.
fn restore_long_strings(value: &mut Value, prefix: &str, strings: &mut [Option<String>]) {
    match value {
        Value::String(s) => {
            if let Some(index) = s
                .strip_prefix(prefix)
                .and_then(|rest| rest.parse::<usize>().ok())
            {
                if let Some(original) = strings.get_mut(index).and_then(Option::take) {
                    *s = original;
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                restore_long_strings(item, prefix, strings);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                restore_long_strings(item, prefix, strings);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Split `raw` into frames of `size` bytes and parse them on the large path.
    fn parse_in_frames(raw: &[u8], size: usize) -> Result<Value, String> {
        let frames: Vec<Bytes> = raw.chunks(size).map(Bytes::copy_from_slice).collect();
        let spans = find_long_strings(&frames);
        let nonce = "0123456789abcdef";
        let (skeleton, strings) =
            split_frames(frames, raw.len(), &spans, nonce).map_err(|e| e.to_string())?;
        let mut value: Value = serde_json::from_slice(&skeleton).map_err(|e| e.to_string())?;
        let mut strings: Vec<Option<String>> = strings.into_iter().map(Some).collect();
        restore_long_strings(
            &mut value,
            &format!("{PLACEHOLDER_PREFIX}{nonce}-"),
            &mut strings,
        );
        Ok(value)
    }

    fn long(piece: &str) -> String {
        piece.repeat(LONG_STRING / piece.len() + 3)
    }

    #[test]
    fn matches_from_slice_for_valid_documents() {
        let docs = vec![
            json!({"model": "m", "messages": [{"role": "user", "content": long("x")}]}),
            json!({"a": long("line\n\"quoted\"\t\\ é 中文 🎉 \u{1}"), "b": [long("y"), 1, 2.5, null]}),
            json!([long("z"), {"k": long("w")}, long("\u{7f}/")]),
            json!({"empty": "", "short": "s", "n": -1, "big": long("q")}),
            json!(long("root")),
        ];
        for doc in docs {
            let raw = serde_json::to_vec(&doc).unwrap();
            for size in [1, 7, 4096, raw.len()] {
                if size == 1 && raw.len() > 400_000 {
                    continue;
                }
                assert_eq!(
                    parse_in_frames(&raw, size).unwrap(),
                    doc,
                    "frame size {size}"
                );
            }
            let frames = raw.chunks(8192).map(Bytes::copy_from_slice).collect();
            assert_eq!(parse_frames(frames, raw.len()).unwrap(), doc);
        }
    }

    #[test]
    fn hand_written_escapes_and_whitespace_match_from_slice() {
        let body = long("ab");
        let raw = format!(
            "{{ \"text\" : \"{body}\\u00e9\\ud83c\\udf89\\/\\b\\f\" ,\n \"{body}\"\n:\t\"{body}\" , \"list\": [ \"{body}\" ] }}"
        );
        let expected: Value = serde_json::from_str(&raw).unwrap();
        for size in [3, 1000, raw.len()] {
            assert_eq!(parse_in_frames(raw.as_bytes(), size).unwrap(), expected);
        }
        // Keys are never extracted.
        let spans = find_long_strings(&[Bytes::from(raw.clone())]);
        assert_eq!(spans.len(), 3);
    }

    #[test]
    fn irregular_strings_are_left_to_serde_json() {
        let body = long("a");
        for bad in [
            format!("{{\"s\": \"{body}\\ud800\"}}"),
            format!("{{\"s\": \"{body}\\udc00x\"}}"),
            format!("{{\"s\": \"{body}\\ud800\\u0041\"}}"),
            format!("{{\"s\": \"{body}\\x\"}}"),
            format!("{{\"s\": \"{body}\\u12g4\"}}"),
            format!("{{\"s\": \"{body}\u{1}\"}}"),
            format!("{{\"s\": \"{body}\""),
            format!("{{\"s\": \"{body}\" \"t\"}}"),
        ] {
            assert!(
                serde_json::from_str::<Value>(&bad).is_err(),
                "fixture must be invalid: {}",
                &bad[bad.len() - 20..]
            );
            assert!(parse_in_frames(bad.as_bytes(), 4096).is_err());
        }
        // A lone surrogate inside a short string is still serde_json's error.
        let raw = format!("{{\"a\": \"{body}\", \"b\": \"\\ud800\"}}");
        let err = parse_in_frames(raw.as_bytes(), 4096).unwrap_err();
        assert!(err.contains("hex escape"), "{err}");
    }

    #[test]
    fn invalid_utf8_in_a_long_string_is_rejected() {
        let mut raw = b"{\"s\": \"".to_vec();
        raw.extend(std::iter::repeat_n(b'a', LONG_STRING));
        raw.extend_from_slice(&[0xff, b'"', b'}']);
        assert!(serde_json::from_slice::<Value>(&raw).is_err());
        assert!(parse_in_frames(&raw, 4096).is_err());
    }

    #[test]
    fn a_user_string_that_looks_like_a_placeholder_is_kept() {
        let body = long("x");
        let doc = json!({
            "a": body,
            "b": format!("{PLACEHOLDER_PREFIX}0123456789abcdef-0"),
            "c": format!("{PLACEHOLDER_PREFIX}other-0"),
        });
        // The nonce differs per request, so only the real placeholder matches.
        let raw = serde_json::to_vec(&doc).unwrap();
        let frames = raw.chunks(8192).map(Bytes::copy_from_slice).collect();
        assert_eq!(parse_frames(frames, raw.len()).unwrap(), doc);
    }

    /// Differential check against `serde_json::from_slice` on generated
    /// documents with long strings full of (valid and invalid) escapes.
    #[test]
    fn randomized_documents_agree_with_from_slice() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let pieces = [
            "a",
            "é",
            "中",
            "🎉",
            "\\n",
            "\\\"",
            "\\\\",
            "\\/",
            "\\b",
            "\\f",
            "\\r",
            "\\t",
            "\\u0041",
            "\\u00e9",
            "\\u4e2d",
            "\\ud83c\\udf89",
            "\\uD83D\\uDE00",
            " ",
        ];
        let rare = ["\\ud800", "\\udc00", "\\x", "\\u12", "\u{1}", "\\uZZZZ"];
        for round in 0..60 {
            let mut doc = String::from("{");
            let members = 1 + next(4);
            for m in 0..members {
                if m > 0 {
                    doc.push_str(if next(2) == 0 { "," } else { " ,\n " });
                }
                doc.push_str(&format!("\"k{m}\""));
                doc.push_str(if next(2) == 0 { ":" } else { " : " });
                let mut s = String::from("\"");
                let target = if next(3) == 0 {
                    100
                } else {
                    LONG_STRING + next(5000)
                };
                while s.len() < target {
                    s.push_str(pieces[next(pieces.len())]);
                }
                if round % 5 == 0 && next(2) == 0 {
                    s.push_str(rare[next(rare.len())]);
                }
                s.push('"');
                if next(4) == 0 {
                    doc.push_str(&format!("[{s}, 1.5e3, {{\"n\": {s}}}]"));
                } else {
                    doc.push_str(&s);
                }
            }
            doc.push('}');
            let expected = serde_json::from_slice::<Value>(doc.as_bytes());
            let frame = 1 + next(20_000);
            let actual = parse_in_frames(doc.as_bytes(), frame);
            match expected {
                Ok(expected) => assert_eq!(actual.unwrap(), expected, "round {round}"),
                Err(_) => assert!(actual.is_err(), "round {round} must fail"),
            }
        }
    }

    #[tokio::test]
    async fn read_json_body_handles_empty_small_and_large_bodies() {
        let empty = http_body_util::Full::new(Bytes::new());
        assert_eq!(read_json_body(empty).await.unwrap(), None);

        let small = http_body_util::Full::new(Bytes::from_static(b"{\"a\":1}"));
        assert_eq!(read_json_body(small).await.unwrap(), Some(json!({"a": 1})));

        let bad = http_body_util::Full::new(Bytes::from_static(b"{\"a\":"));
        let err = read_json_body(bad).await.unwrap_err().to_string();
        assert!(err.contains("Failed to parse request body"), "{err}");

        let doc = json!({"content": "é\n".repeat(LARGE_BODY)});
        let raw = serde_json::to_vec(&doc).unwrap();
        let stream = futures::stream::iter(
            raw.chunks(16 * 1024)
                .map(|c| Ok::<_, std::io::Error>(http_body::Frame::data(Bytes::copy_from_slice(c))))
                .collect::<Vec<_>>(),
        );
        let body = http_body_util::StreamBody::new(stream);
        assert_eq!(read_json_body(body).await.unwrap(), Some(doc));
    }
}
