#[inline]
pub(crate) fn strip_sse_field<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    line.strip_prefix(&format!("{field}: "))
        .or_else(|| line.strip_prefix(&format!("{field}:")))
}

#[inline]
pub(crate) fn take_sse_block(buffer: &mut String) -> Option<String> {
    let mut best: Option<(usize, usize)> = None;

    for (delimiter, len) in [("\r\n\r\n", 4usize), ("\n\n", 2usize)] {
        if let Some(pos) = buffer.find(delimiter) {
            if best.is_none_or(|(best_pos, _)| pos < best_pos) {
                best = Some((pos, len));
            }
        }
    }

    let (pos, len) = best?;
    let block = buffer[..pos].to_string();
    buffer.drain(..pos + len);
    Some(block)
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
    use super::{append_utf8_safe, strip_sse_field, take_sse_block};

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

/// Maximum bytes allowed for a single SSE event (between delimiters).
pub(crate) const MAX_SSE_EVENT_BYTES: usize = 16 * 1024 * 1024;

/// Normalizes an upstream SSE byte stream before any parser sees it:
///
/// * **EOF flush** — if the upstream closes without a trailing blank line, a
///   `\n\n` delimiter is appended so the final event (often the one carrying
///   usage or the finish reason) is not silently dropped by
///   `take_sse_block`-style parsers.
/// * **Size cap** — an upstream that never sends a delimiter would otherwise
///   grow parser buffers without bound; the stream fails once a single event
///   exceeds [`MAX_SSE_EVENT_BYTES`].
pub(crate) fn normalize_sse_stream<S>(
    stream: S,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send
where
    S: futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
{
    normalize_sse_stream_with_limit(stream, MAX_SSE_EVENT_BYTES)
}

pub(crate) fn normalize_sse_stream_with_limit<S>(
    stream: S,
    max_event_bytes: usize,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send
where
    S: futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
{
    use futures::StreamExt;

    async_stream::stream! {
        let mut stream = Box::pin(stream);
        // Bytes seen since the last event delimiter, and whether any of them
        // are non-whitespace (i.e. an unterminated event is pending).
        let mut pending_len: usize = 0;
        let mut pending_content = false;
        // Last 3 bytes, to recognise delimiters split across chunks.
        let mut tail: Vec<u8> = Vec::with_capacity(3);

        while let Some(item) = stream.next().await {
            match item {
                Ok(bytes) => {
                    for &b in bytes.iter() {
                        tail.push(b);
                        if tail.len() > 4 {
                            tail.remove(0);
                        }
                        let delimited = tail.ends_with(b"\n\n") || tail.ends_with(b"\r\n\r\n");
                        if delimited {
                            pending_len = 0;
                            pending_content = false;
                        } else {
                            pending_len += 1;
                            if !b.is_ascii_whitespace() {
                                pending_content = true;
                            }
                        }
                    }
                    if pending_len > max_event_bytes {
                        yield Err(std::io::Error::other(format!(
                            "SSE event exceeds {max_event_bytes} bytes without a delimiter"
                        )));
                        return;
                    }
                    yield Ok(bytes);
                }
                Err(e) => {
                    yield Err(e);
                    return;
                }
            }
        }

        if pending_content {
            yield Ok(bytes::Bytes::from_static(b"\n\n"));
        }
    }
}

#[cfg(test)]
mod normalize_tests {
    use super::*;
    use futures::StreamExt;

    async fn collect(chunks: Vec<&'static [u8]>, limit: usize) -> (String, bool) {
        let items: Vec<Result<bytes::Bytes, std::io::Error>> = chunks
            .into_iter()
            .map(|c| Ok(bytes::Bytes::from_static(c)))
            .collect();
        let mut out = String::new();
        let mut errored = false;
        let mut s = Box::pin(normalize_sse_stream_with_limit(
            futures::stream::iter(items),
            limit,
        ));
        while let Some(item) = s.next().await {
            match item {
                Ok(b) => out.push_str(&String::from_utf8_lossy(&b)),
                Err(_) => errored = true,
            }
        }
        (out, errored)
    }

    #[tokio::test]
    async fn appends_delimiter_when_last_event_is_unterminated() {
        let (out, err) = collect(vec![b"data: a\n\n", b"data: {\"usage\":1}"], 1024).await;
        assert!(!err);
        assert_eq!(out, "data: a\n\ndata: {\"usage\":1}\n\n");
        let mut buf = out.clone();
        let mut blocks = Vec::new();
        while let Some(b) = take_sse_block(&mut buf) {
            blocks.push(b);
        }
        assert_eq!(blocks.len(), 2, "final event must be parseable");
    }

    #[tokio::test]
    async fn leaves_terminated_streams_untouched() {
        let (out, _) = collect(vec![b"data: a\r\n", b"\r\n"], 1024).await;
        assert_eq!(out, "data: a\r\n\r\n");
        let (out, _) = collect(vec![b"data: a\n", b"\n", b"  \n"], 1024).await;
        assert_eq!(out, "data: a\n\n  \n");
    }

    #[tokio::test]
    async fn oversized_event_fails_the_stream() {
        let (_, err) = collect(
            vec![b"data: aaaaaaaaaaaaaaaaaaaa", b"aaaaaaaaaaaaaaaaaaaa"],
            16,
        )
        .await;
        assert!(err);
    }
}

/// Incremental SSE block decoder shared by all streaming converters.
///
/// Owns the UTF-8 carry-over (multi-byte characters split across chunks),
/// splits on both `\n\n` and `\r\n\r\n`, enforces a per-event size cap and
/// flushes a trailing block without delimiter at end of stream.
pub(crate) struct SseDecoder {
    buffer: String,
    remainder: Vec<u8>,
    max_event_bytes: usize,
}

impl Default for SseDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl SseDecoder {
    pub(crate) fn new() -> Self {
        Self::with_limit(MAX_SSE_EVENT_BYTES)
    }

    pub(crate) fn with_limit(max_event_bytes: usize) -> Self {
        Self {
            buffer: String::new(),
            remainder: Vec::new(),
            max_event_bytes,
        }
    }

    /// Feeds bytes and returns every complete block (raw text between
    /// delimiters). When a single event exceeds the cap the pending data is
    /// discarded and an error is returned.
    pub(crate) fn push(&mut self, bytes: &[u8]) -> Result<Vec<String>, std::io::Error> {
        append_utf8_safe(&mut self.buffer, &mut self.remainder, bytes);
        let mut blocks = Vec::new();
        while let Some(block) = take_sse_block(&mut self.buffer) {
            blocks.push(block);
        }
        if self.buffer.len() > self.max_event_bytes {
            self.buffer.clear();
            return Err(std::io::Error::other(format!(
                "SSE event exceeds {} bytes without a delimiter",
                self.max_event_bytes
            )));
        }
        Ok(blocks)
    }

    /// Feeds bytes, logging and dropping oversized data instead of failing.
    pub(crate) fn push_lossy(&mut self, bytes: &[u8]) -> Vec<String> {
        match self.push(bytes) {
            Ok(blocks) => blocks,
            Err(e) => {
                log::warn!("[SSE] {e}");
                Vec::new()
            }
        }
    }

    /// End of stream: returns the trailing block if it holds any content.
    ///
    /// Upstream SSE bodies are already delimiter-terminated by
    /// [`normalize_sse_stream`], so production loops don't need this; it is
    /// kept for inputs that bypass normalization.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn finish(&mut self) -> Option<String> {
        if !self.remainder.is_empty() {
            let rest = std::mem::take(&mut self.remainder);
            self.buffer.push_str(&String::from_utf8_lossy(&rest));
        }
        let rest = std::mem::take(&mut self.buffer);
        (!rest.trim().is_empty()).then_some(rest)
    }
}

/// A parsed SSE event: `event:` name and the `data:` lines joined with `\n`
/// (per the SSE spec). Comment lines (`:`) are ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

impl SseEvent {
    pub(crate) fn parse(block: &str) -> Option<Self> {
        let mut event = None;
        let mut data: Vec<&str> = Vec::new();
        for line in block.lines() {
            if line.starts_with(':') {
                continue;
            }
            if let Some(v) = strip_sse_field(line, "event") {
                event = Some(v.trim().to_string());
            } else if let Some(v) = strip_sse_field(line, "data") {
                data.push(v);
            }
        }
        if event.is_none() && data.is_empty() {
            return None;
        }
        Some(Self {
            event,
            data: data.join("\n"),
        })
    }
}

#[cfg(test)]
mod decoder_tests {
    use super::*;

    #[test]
    fn random_chunk_splits_produce_identical_blocks() {
        let input = "event: a\ndata: {\"t\":\"你好\"}\n\nevent: b\r\ndata: x\r\n\r\ndata: tail";
        let bytes = input.as_bytes();
        let reference = {
            let mut d = SseDecoder::new();
            let mut v = d.push(bytes).unwrap();
            v.extend(d.finish());
            v
        };
        assert_eq!(reference.len(), 3);
        // deterministic pseudo-random chunking
        let mut seed: u64 = 42;
        for _ in 0..200 {
            let mut d = SseDecoder::new();
            let mut out = Vec::new();
            let mut i = 0;
            while i < bytes.len() {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let n = 1 + (seed >> 33) as usize % 7;
                let end = (i + n).min(bytes.len());
                out.extend(d.push(&bytes[i..end]).unwrap());
                i = end;
            }
            out.extend(d.finish());
            assert_eq!(out, reference);
        }
    }

    #[test]
    fn oversized_event_errors() {
        let mut d = SseDecoder::with_limit(8);
        assert!(d.push(b"data: 0123456789").is_err());
        assert!(d.push(b"data: ok\n\n").is_ok());
    }

    #[test]
    fn event_parse_joins_multiline_data_and_skips_comments() {
        let ev = SseEvent::parse(": ping\nevent: delta\ndata: a\ndata: b").unwrap();
        assert_eq!(ev.event.as_deref(), Some("delta"));
        assert_eq!(ev.data, "a\nb");
        assert!(SseEvent::parse(": keepalive").is_none());
    }
}
