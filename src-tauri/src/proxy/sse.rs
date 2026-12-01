#[inline]
pub(crate) fn strip_sse_field<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    // NX-01: no per-line `format!` allocations on the streaming hot path.
    let rest = line.strip_prefix(field)?.strip_prefix(':')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

/// Maximum size of a single buffered SSE event. An upstream that never sends
/// an event delimiter must not grow the buffer without bound.
pub(crate) const MAX_SSE_EVENT_BYTES: usize = 32 * 1024 * 1024;

/// Pop the next complete SSE event block (without its terminating blank line)
/// from `buffer`. Supports `\n\n`, `\r\n\r\n` and `\r\r` delimiters (SSE spec).
///
/// If the buffer exceeds [`MAX_SSE_EVENT_BYTES`] without a delimiter, the
/// whole buffer is returned as one block so memory stays bounded.
#[inline]
pub(crate) fn take_sse_block(buffer: &mut String) -> Option<String> {
    let Some((pos, len)) = find_sse_delimiter(buffer.as_bytes()) else {
        if buffer.len() > MAX_SSE_EVENT_BYTES {
            log::warn!(
                "[SSE] event exceeded {} bytes without a delimiter; flushing",
                MAX_SSE_EVENT_BYTES
            );
            return Some(std::mem::take(buffer));
        }
        return None;
    };
    let block = buffer[..pos].to_string();
    buffer.drain(..pos + len);
    Some(block)
}

/// Borrowing variant of [`take_sse_block`] (NX-01): returns the next complete
/// block of `buffer[*from..]` and advances `from` past it, without copying
/// the block or shifting the buffer. The caller drains `..from` once it is
/// done with the borrowed blocks. Same blocks, same size cap.
pub(crate) fn next_sse_block<'a>(buffer: &'a str, from: &mut usize) -> Option<&'a str> {
    let rest = &buffer[*from..];
    match find_sse_delimiter(rest.as_bytes()) {
        Some((pos, len)) => {
            *from += pos + len;
            Some(&rest[..pos])
        }
        None if rest.len() > MAX_SSE_EVENT_BYTES => {
            log::warn!(
                "[SSE] event exceeded {} bytes without a delimiter; flushing",
                MAX_SSE_EVENT_BYTES
            );
            *from = buffer.len();
            Some(rest)
        }
        None => None,
    }
}

/// Earliest SSE event delimiter (`\r\n\r\n`, `\n\n` or `\r\r`) in `bytes`
/// as `(position, length)`. NX-01: one pass that stops at the first
/// delimiter, instead of three searches over the whole buffer per event.
fn find_sse_delimiter(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut from = 0;
    // CA-17: SIMD search for line breaks (was a byte-by-byte scan).
    while let Some(offset) = memchr::memchr2(b'\n', b'\r', &bytes[from..]) {
        let i = from + offset;
        let rest = &bytes[i..];
        if rest.starts_with(b"\r\n\r\n") {
            return Some((i, 4));
        }
        if rest.starts_with(b"\n\n") || rest.starts_with(b"\r\r") {
            return Some((i, 2));
        }
        from = i + 1;
    }
    None
}

/// Normalize one SSE event block into lines, joining multiple `data:` lines
/// into a single `data: ...` line with `\n` separators as required by the SSE
/// spec. Other lines (`event:`, `id:`, comments) are kept in order.
pub(crate) fn sse_block_lines(block: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut data_index: Option<usize> = None;
    let mut data_parts: Vec<&str> = Vec::new();
    for raw in block.split(['\n', '\r']) {
        if raw.is_empty() {
            continue;
        }
        if let Some(data) = strip_sse_field(raw, "data") {
            if data_index.is_none() {
                data_index = Some(out.len());
                out.push(String::new());
            }
            data_parts.push(data);
        } else if raw == "data" {
            if data_index.is_none() {
                data_index = Some(out.len());
                out.push(String::new());
            }
            data_parts.push("");
        } else {
            out.push(raw.to_string());
        }
    }
    if let Some(i) = data_index {
        out[i] = format!("data: {}", data_parts.join("\n"));
    }
    out
}

/// The `data` payload of one SSE event block: what
/// `strip_sse_field(line, "data")` returns for the `data:` line of
/// [`sse_block_lines`] (multiple `data:` lines joined with `\n`), or `None`
/// when the block has no data line. NX-01: borrows from `block` unless the
/// event has several data lines, so the converters' hot path does not
/// allocate a line vector and a joined copy per event.
pub(crate) fn sse_block_data(block: &str) -> Option<std::borrow::Cow<'_, str>> {
    // CA-17: the common shape, a single `data:` line, without splitting the
    // block into lines.
    if memchr::memchr2(b'\n', b'\r', block.as_bytes()).is_none() {
        return match strip_sse_field(block, "data") {
            Some(data) => Some(std::borrow::Cow::Borrowed(data)),
            None if block == "data" => Some(std::borrow::Cow::Borrowed("")),
            None => None,
        };
    }
    let mut first: Option<&str> = None;
    let mut joined: Option<String> = None;
    for raw in block.split(['\n', '\r']) {
        if raw.is_empty() {
            continue;
        }
        let part = match strip_sse_field(raw, "data") {
            Some(data) => data,
            None if raw == "data" => "",
            None => continue,
        };
        if let Some(joined) = joined.as_mut() {
            joined.push('\n');
            joined.push_str(part);
        } else if let Some(first) = first {
            let mut out = String::with_capacity(first.len() + part.len() + 1);
            out.push_str(first);
            out.push('\n');
            out.push_str(part);
            joined = Some(out);
        } else {
            first = Some(part);
        }
    }
    joined
        .map(std::borrow::Cow::Owned)
        .or(first.map(std::borrow::Cow::Borrowed))
}

/// Wrap an upstream byte stream so it always ends with an SSE event
/// delimiter. Consumers that only process complete blocks therefore also see
/// a final event that the upstream sent without a trailing blank line, instead
/// of silently dropping it.
pub(crate) fn terminate_sse_stream<S, E>(
    stream: S,
) -> impl futures::Stream<Item = Result<bytes::Bytes, E>> + Send
where
    S: futures::Stream<Item = Result<bytes::Bytes, E>> + Send,
    E: Send,
{
    use futures::StreamExt;
    stream.chain(futures::stream::once(async {
        Ok(bytes::Bytes::from_static(b"\n\n"))
    }))
}

/// Append raw bytes to a UTF-8 `String` buffer, correctly handling multi-byte
/// characters that are split across chunk boundaries.
///
/// `remainder` accumulates trailing bytes from the previous chunk that form an
/// incomplete UTF-8 sequence (at most 3 bytes under normal operation). On each
/// call the remainder is prepended to `new_bytes`, the longest valid UTF-8
/// prefix is appended to `buffer`, and any trailing incomplete bytes are saved
/// back into `remainder` for the next call.
///
/// A defensive guard discards `remainder` via lossy conversion if it ever
/// exceeds 3 bytes, which cannot happen with well-formed UTF-8 streams.
pub(crate) fn append_utf8_safe(buffer: &mut String, remainder: &mut Vec<u8>, new_bytes: &[u8]) {
    // Build the byte slice to decode: prepend any leftover bytes from previous chunk.
    let (owned, bytes): (Option<Vec<u8>>, &[u8]) = if remainder.is_empty() {
        (None, new_bytes)
    } else {
        // Defensive guard: remainder should never exceed 3 bytes (max incomplete
        // UTF-8 sequence is 3 bytes: a 4-byte char missing its last byte). If it
        // does, the stream is producing genuinely invalid bytes; flush them lossy
        // and start fresh.
        if remainder.len() > 3 {
            buffer.push_str(&String::from_utf8_lossy(remainder));
            remainder.clear();
            (None, new_bytes)
        } else {
            let mut combined = std::mem::take(remainder);
            combined.extend_from_slice(new_bytes);
            (Some(combined), &[])
        }
    };
    let input = owned.as_deref().unwrap_or(bytes);

    // Decode loop: consume all valid UTF-8 and any genuinely invalid bytes,
    // only leaving a trailing incomplete sequence in remainder.
    let mut pos = 0;
    loop {
        match std::str::from_utf8(&input[pos..]) {
            Ok(s) => {
                buffer.push_str(s);
                // Everything consumed – remainder stays empty.
                return;
            }
            Err(e) => {
                let valid_up_to = pos + e.valid_up_to();
                let valid_slice = &input[pos..valid_up_to];
                match std::str::from_utf8(valid_slice) {
                    Ok(valid) => buffer.push_str(valid),
                    Err(_) => buffer.push_str(&String::from_utf8_lossy(valid_slice)),
                }
                if let Some(invalid_len) = e.error_len() {
                    // Genuinely invalid byte(s) – emit U+FFFD and continue.
                    buffer.push('\u{FFFD}');
                    pos = valid_up_to + invalid_len;
                } else {
                    // Incomplete trailing sequence – stash for next chunk.
                    *remainder = input[valid_up_to..].to_vec();
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        append_utf8_safe, sse_block_data, sse_block_lines, strip_sse_field, take_sse_block,
    };

    #[test]
    fn take_sse_block_supports_cr_delimiters() {
        let mut buffer = "data: a\r\rdata: b\r\r".to_string();
        assert_eq!(take_sse_block(&mut buffer), Some("data: a".to_string()));
        assert_eq!(take_sse_block(&mut buffer), Some("data: b".to_string()));
        assert_eq!(take_sse_block(&mut buffer), None);
    }

    #[test]
    fn take_sse_block_picks_earliest_delimiter() {
        let mut buffer = "data: a\n\ndata: b\r\n\r\n".to_string();
        assert_eq!(take_sse_block(&mut buffer), Some("data: a".to_string()));
        assert_eq!(take_sse_block(&mut buffer), Some("data: b".to_string()));
    }

    #[test]
    fn find_sse_delimiter_matches_earliest_of_three_searches() {
        // The pre-NX-01 algorithm: earliest of the three delimiters.
        fn reference(s: &str) -> Option<(usize, usize)> {
            let mut best: Option<(usize, usize)> = None;
            for (delimiter, len) in [("\r\n\r\n", 4usize), ("\n\n", 2), ("\r\r", 2)] {
                if let Some(pos) = s.find(delimiter) {
                    if best.is_none_or(|(b, _)| pos < b) {
                        best = Some((pos, len));
                    }
                }
            }
            best
        }
        // Every string of length ≤ 7 over {a, \n, \r}.
        let alphabet = ['a', '\n', '\r'];
        let mut inputs = vec![String::new()];
        for _ in 0..7 {
            let next: Vec<String> = inputs
                .iter()
                .flat_map(|s| alphabet.iter().map(move |c| format!("{s}{c}")))
                .collect();
            inputs.extend(next.clone());
            inputs = next.into_iter().chain(inputs).collect();
            inputs.sort();
            inputs.dedup();
        }
        assert!(inputs.len() > 3000);
        for s in &inputs {
            assert_eq!(
                super::find_sse_delimiter(s.as_bytes()),
                reference(s),
                "{s:?}"
            );
        }
    }

    #[test]
    fn next_sse_block_yields_the_same_blocks_as_take_sse_block() {
        for input in [
            "data: a\n\ndata: b\r\n\r\nevent: x\rdata: c\r\rtail",
            "\n\n\n\ndata: only\n\n",
            "no delimiter yet",
            "",
        ] {
            let mut owned = input.to_string();
            let mut expected = Vec::new();
            while let Some(block) = take_sse_block(&mut owned) {
                expected.push(block);
            }
            let mut from = 0;
            let mut got = Vec::new();
            while let Some(block) = super::next_sse_block(input, &mut from) {
                got.push(block.to_string());
            }
            assert_eq!(got, expected, "{input:?}");
            assert_eq!(&input[from..], owned, "{input:?}");
        }
    }

    #[test]
    fn sse_block_data_matches_sse_block_lines() {
        for block in [
            "data: {\"a\":1}",
            "event: message\ndata: {\"a\":\ndata: 1}\nid: 7",
            "event: ping",
            "data",
            "data:\ndata",
            "data:  two spaces",
            "data:x\r\ndata: y",
            ": comment\ndata: z",
            "",
        ] {
            let lines = sse_block_lines(block);
            let expected = lines.iter().find_map(|l| strip_sse_field(l, "data"));
            assert_eq!(sse_block_data(block).as_deref(), expected, "{block:?}");
        }
        assert!(matches!(
            sse_block_data("event: x\ndata: {}"),
            Some(std::borrow::Cow::Borrowed("{}"))
        ));
    }

    #[test]
    fn sse_block_lines_joins_multiline_data() {
        let lines = sse_block_lines("event: message\ndata: {\"a\":\ndata: 1}\nid: 7");
        assert_eq!(lines, vec!["event: message", "data: {\"a\":\n1}", "id: 7"]);
        let joined = strip_sse_field(&lines[1], "data").unwrap();
        let value: serde_json::Value = serde_json::from_str(joined).unwrap();
        assert_eq!(value["a"], 1);
    }

    #[test]
    fn sse_block_lines_keeps_single_data_line() {
        assert_eq!(sse_block_lines("data: [DONE]"), vec!["data: [DONE]"]);
        assert_eq!(sse_block_lines(": keepalive"), vec![": keepalive"]);
    }

    #[tokio::test]
    async fn terminate_sse_stream_flushes_final_event() {
        use futures::StreamExt;
        let upstream = futures::stream::iter(vec![
            Ok::<_, std::io::Error>(bytes::Bytes::from_static(b"data: one\n\n")),
            Ok(bytes::Bytes::from_static(b"data: two")),
        ]);
        let mut stream = Box::pin(super::terminate_sse_stream(upstream));
        let mut buffer = String::new();
        let mut blocks = Vec::new();
        while let Some(chunk) = stream.next().await {
            buffer.push_str(std::str::from_utf8(&chunk.unwrap()).unwrap());
            while let Some(block) = take_sse_block(&mut buffer) {
                blocks.push(block);
            }
        }
        assert_eq!(blocks, vec!["data: one", "data: two"]);
    }

    #[test]
    fn strip_sse_field_accepts_optional_space() {
        assert_eq!(
            strip_sse_field("data: {\"ok\":true}", "data"),
            Some("{\"ok\":true}")
        );
        assert_eq!(
            strip_sse_field("data:{\"ok\":true}", "data"),
            Some("{\"ok\":true}")
        );
        assert_eq!(
            strip_sse_field("event: message_start", "event"),
            Some("message_start")
        );
        assert_eq!(
            strip_sse_field("event:message_start", "event"),
            Some("message_start")
        );
        assert_eq!(strip_sse_field("id:1", "data"), None);
    }

    #[test]
    fn take_sse_block_supports_lf_delimiters() {
        let mut buffer = "data: {\"ok\":true}\n\nrest".to_string();

        assert_eq!(
            take_sse_block(&mut buffer),
            Some("data: {\"ok\":true}".to_string())
        );
        assert_eq!(buffer, "rest");
    }

    #[test]
    fn take_sse_block_supports_crlf_delimiters() {
        let mut buffer = "data: {\"ok\":true}\r\n\r\nrest".to_string();

        assert_eq!(
            take_sse_block(&mut buffer),
            Some("data: {\"ok\":true}".to_string())
        );
        assert_eq!(buffer, "rest");
    }

    // ------------------------------------------------------------------
    // append_utf8_safe tests
    // ------------------------------------------------------------------

    #[test]
    fn ascii_passthrough() {
        let mut buf = String::new();
        let mut rem = Vec::new();
        append_utf8_safe(&mut buf, &mut rem, b"hello world");
        assert_eq!(buf, "hello world");
        assert!(rem.is_empty());
    }

    #[test]
    fn complete_multibyte_in_single_chunk() {
        let mut buf = String::new();
        let mut rem = Vec::new();
        append_utf8_safe(&mut buf, &mut rem, "你好世界".as_bytes());
        assert_eq!(buf, "你好世界");
        assert!(rem.is_empty());
    }

    #[test]
    fn split_multibyte_across_two_chunks() {
        // "你" = E4 BD A0 (3 bytes)
        let bytes = "你".as_bytes();
        assert_eq!(bytes.len(), 3);

        let mut buf = String::new();
        let mut rem = Vec::new();

        // Chunk 1: first 2 bytes (incomplete)
        append_utf8_safe(&mut buf, &mut rem, &bytes[..2]);
        assert_eq!(buf, "");
        assert_eq!(rem.len(), 2);

        // Chunk 2: last byte completes the character
        append_utf8_safe(&mut buf, &mut rem, &bytes[2..]);
        assert_eq!(buf, "你");
        assert!(rem.is_empty());
    }

    #[test]
    fn split_four_byte_char_across_chunks() {
        // 😀 = F0 9F 98 80 (4 bytes)
        let bytes = "😀".as_bytes();
        assert_eq!(bytes.len(), 4);

        let mut buf = String::new();
        let mut rem = Vec::new();

        // Send 1 byte at a time
        append_utf8_safe(&mut buf, &mut rem, &bytes[..1]);
        assert_eq!(buf, "");
        assert_eq!(rem.len(), 1);

        append_utf8_safe(&mut buf, &mut rem, &bytes[1..2]);
        assert_eq!(buf, "");
        assert_eq!(rem.len(), 2);

        append_utf8_safe(&mut buf, &mut rem, &bytes[2..3]);
        assert_eq!(buf, "");
        assert_eq!(rem.len(), 3);

        append_utf8_safe(&mut buf, &mut rem, &bytes[3..]);
        assert_eq!(buf, "😀");
        assert!(rem.is_empty());
    }

    #[test]
    fn mixed_ascii_and_split_multibyte() {
        // "hi你" = 68 69 E4 BD A0
        let all = "hi你".as_bytes();
        assert_eq!(all.len(), 5);

        let mut buf = String::new();
        let mut rem = Vec::new();

        // Chunk 1: "hi" + first byte of "你"
        append_utf8_safe(&mut buf, &mut rem, &all[..3]);
        assert_eq!(buf, "hi");
        assert_eq!(rem.len(), 1);

        // Chunk 2: remaining 2 bytes of "你"
        append_utf8_safe(&mut buf, &mut rem, &all[3..]);
        assert_eq!(buf, "hi你");
        assert!(rem.is_empty());
    }

    #[test]
    fn multiple_split_characters_in_sequence() {
        let text = "你好";
        let bytes = text.as_bytes(); // E4 BD A0 E5 A5 BD

        let mut buf = String::new();
        let mut rem = Vec::new();

        // Split in the middle: first char complete + 1 byte of second
        append_utf8_safe(&mut buf, &mut rem, &bytes[..4]);
        assert_eq!(buf, "你");
        assert_eq!(rem.len(), 1);

        // Remaining 2 bytes complete second char
        append_utf8_safe(&mut buf, &mut rem, &bytes[4..]);
        assert_eq!(buf, "你好");
        assert!(rem.is_empty());
    }

    #[test]
    fn empty_chunks_are_harmless() {
        let mut buf = String::new();
        let mut rem = Vec::new();

        append_utf8_safe(&mut buf, &mut rem, b"");
        assert_eq!(buf, "");
        assert!(rem.is_empty());

        append_utf8_safe(&mut buf, &mut rem, b"ok");
        assert_eq!(buf, "ok");

        append_utf8_safe(&mut buf, &mut rem, b"");
        assert_eq!(buf, "ok");
    }

    #[test]
    fn sse_json_with_chinese_split_at_boundary() {
        // Simulates an SSE data line with Chinese content split across chunks
        let json_line = "data: {\"text\":\"你好\"}\n\n";
        let bytes = json_line.as_bytes();

        // Find where "你" starts in the byte stream and split there
        let ni_start = bytes.windows(3).position(|w| w == "你".as_bytes()).unwrap();
        let split_point = ni_start + 1; // split inside "你"

        let mut buf = String::new();
        let mut rem = Vec::new();

        append_utf8_safe(&mut buf, &mut rem, &bytes[..split_point]);
        append_utf8_safe(&mut buf, &mut rem, &bytes[split_point..]);

        assert_eq!(buf, json_line);
        assert!(rem.is_empty());

        // Verify the buffer can be parsed as SSE with valid JSON
        let data = strip_sse_field(buf.lines().next().unwrap(), "data").unwrap();
        let parsed: serde_json::Value = serde_json::from_str(data).unwrap();
        assert_eq!(parsed["text"], "你好");
    }

    #[test]
    fn invalid_bytes_flushed_immediately_not_accumulated() {
        // 0xFF is never valid in UTF-8 – it should be replaced immediately,
        // not stashed in remainder.
        let mut buf = String::new();
        let mut rem = Vec::new();

        // "hi" + invalid byte + "ok"
        append_utf8_safe(&mut buf, &mut rem, b"hi\xFFok");
        assert!(
            rem.is_empty(),
            "remainder should be empty after invalid byte"
        );
        assert!(buf.contains("hi"), "valid prefix must be present");
        assert!(buf.contains("ok"), "valid suffix must be present");
        assert!(buf.contains('\u{FFFD}'), "invalid byte must produce U+FFFD");
    }

    #[test]
    fn invalid_byte_in_slow_path_flushed_immediately() {
        let mut buf = String::new();
        let mut rem = Vec::new();

        // Prime remainder with an incomplete sequence (first byte of "你")
        append_utf8_safe(&mut buf, &mut rem, &"你".as_bytes()[..1]);
        assert_eq!(rem.len(), 1);

        // Next chunk starts with an invalid byte – the stale remainder and the
        // invalid byte should both be flushed, not accumulated.
        append_utf8_safe(&mut buf, &mut rem, b"\xFFworld");
        assert!(rem.is_empty(), "remainder should be empty");
        assert!(
            buf.contains("world"),
            "valid data after invalid byte must appear"
        );
    }

    #[test]
    fn defensive_guard_flushes_oversized_remainder() {
        let mut buf = String::new();
        let mut rem = Vec::new();

        // Manually inject 4 invalid bytes into remainder to trigger the >3 guard.
        // This can't happen with well-formed UTF-8, but tests the safety net.
        rem.extend_from_slice(b"\x80\x80\x80\x80");
        assert_eq!(rem.len(), 4);

        append_utf8_safe(&mut buf, &mut rem, b"hello");
        // The 4 invalid bytes should have been flushed lossy, then "hello" decoded.
        assert!(rem.is_empty(), "remainder must be empty after guard flush");
        assert!(
            buf.contains("hello"),
            "valid data after guard flush must appear"
        );
        // The 4 invalid bytes each produce a U+FFFD
        let replacement_count = buf.chars().filter(|&c| c == '\u{FFFD}').count();
        assert_eq!(
            replacement_count, 4,
            "each invalid byte should produce one U+FFFD"
        );
    }
}
