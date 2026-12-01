/// `line` without its `field:` prefix (one optional space after the colon).
/// PERF-06: no per-call allocation.
#[inline]
pub(crate) fn strip_sse_field<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(field)?.strip_prefix(':')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

/// Position and length of the first SSE block delimiter (`\n\n` or
/// `\r\n\r\n`, whichever starts first) in `bytes`, in one pass.
fn find_block_end(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(offset) = bytes[from..].iter().position(|&b| b == b'\n') {
        let p = from + offset;
        if bytes.get(p + 1) == Some(&b'\n') {
            return Some((p, 2));
        }
        if p >= 1
            && bytes[p - 1] == b'\r'
            && bytes.get(p + 1) == Some(&b'\r')
            && bytes.get(p + 2) == Some(&b'\n')
        {
            return Some((p - 1, 4));
        }
        from = p + 1;
    }
    None
}

/// The pre-PERF-06 whole-buffer framing (quadratic on large bodies).
/// Production code uses [`Codec`]; this is kept only for the frozen
/// pre-IR bridge implementations the corpus tests compare against
/// (`tests/fixtures/bridge/legacy_streams`).
#[cfg(test)]
pub(crate) fn take_sse_block(buffer: &mut String) -> Option<String> {
    let (pos, len) = find_block_end(buffer.as_bytes())?;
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

/// One parsed SSE frame (REF-04 `sse::Codec`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SseFrame {
    /// The last `event:` field, trimmed (`None` when the frame has none).
    pub event: Option<String>,
    /// Every `data:` field, in order.
    pub data_lines: Vec<String>,
}

impl SseFrame {
    /// Parse one block (as returned by [`Codec::next_block`]).
    pub(crate) fn parse(block: &str) -> Self {
        Self::parse_with(block, false)
    }

    /// Like [`Self::parse`], but field names may be indented (`  data: …`).
    /// The non-streaming SSE fallbacks accept such bodies (their sniffing
    /// trims too), so they must not drop those lines (REF-20, C4).
    pub(crate) fn parse_lenient(block: &str) -> Self {
        Self::parse_with(block, true)
    }

    fn parse_with(block: &str, trim_indent: bool) -> Self {
        let mut frame = SseFrame::default();
        for line in block.lines() {
            let line = if trim_indent { line.trim_start() } else { line };
            if let Some(event) = strip_sse_field(line, "event") {
                frame.event = Some(event.trim().to_string());
            } else if let Some(data) = strip_sse_field(line, "data") {
                frame.data_lines.push(data.to_string());
            }
        }
        frame
    }

    /// The `data:` fields joined with `\n` (the SSE spec's data buffer);
    /// `None` when the frame has no data.
    pub(crate) fn data(&self) -> Option<String> {
        (!self.data_lines.is_empty()).then(|| self.data_lines.join("\n"))
    }
}

/// PERF-06: the most unframed SSE text the codec holds; a stream that sends
/// more without a blank line is cut (its pending text is dropped).
pub(crate) const MAX_SSE_PENDING: usize = 8 * 1024 * 1024;

/// Shared SSE codec for the protocol bridges (REF-04): an incremental,
/// UTF-8-safe frame decoder for upstream bytes plus the encoder for the
/// events the bridges emit. The three streaming converters used to repeat
/// this buffering and framing each.
///
/// PERF-06: decoding is linear in the input — consumed text is skipped by an
/// offset (and compacted in bulk), and the delimiter search resumes where the
/// previous one stopped instead of rescanning the whole buffer.
#[derive(Debug, Default)]
pub(crate) struct Codec {
    buffer: String,
    utf8_remainder: Vec<u8>,
    /// Start of the unconsumed text in `buffer`.
    start: usize,
    /// `buffer[start..scanned]` holds no complete delimiter.
    scanned: usize,
    overflowed: bool,
}

impl Codec {
    /// Feed upstream bytes (multi-byte characters may be split across calls).
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        if self.start > 0 && self.start * 2 >= self.buffer.len() {
            self.buffer.drain(..self.start);
            self.scanned -= self.start;
            self.start = 0;
        }
        append_utf8_safe(&mut self.buffer, &mut self.utf8_remainder, bytes);
        if self.buffer.len() - self.start > MAX_SSE_PENDING {
            log::warn!(
                "[SSE] event exceeds {} MB without a delimiter; dropping it",
                MAX_SSE_PENDING / (1024 * 1024)
            );
            self.overflowed = true;
            self.clear();
        }
    }

    /// A codec over a complete, already-buffered body (no size cap: the body
    /// was bounded when it was read).
    pub(crate) fn from_text(text: &str) -> Self {
        Self {
            buffer: text.to_string(),
            ..Self::default()
        }
    }

    /// Whether [`Self::push`] ever dropped an oversized event.
    #[cfg(test)]
    pub(crate) fn overflowed(&self) -> bool {
        self.overflowed
    }

    /// Take the next complete block (text before a blank line), if any.
    pub(crate) fn next_block(&mut self) -> Option<String> {
        // A delimiter straddling the previous scan's end starts at most 3
        // bytes before it.
        let from = self.start.max(self.scanned.saturating_sub(3));
        match find_block_end(&self.buffer.as_bytes()[from..]) {
            Some((pos, len)) => {
                let end = from + pos;
                let block = self.buffer[self.start..end].to_string();
                self.start = end + len;
                self.scanned = self.start;
                Some(block)
            }
            None => {
                self.scanned = self.buffer.len();
                None
            }
        }
    }

    /// Text received but not yet framed.
    pub(crate) fn pending(&self) -> &str {
        &self.buffer[self.start..]
    }

    /// Drop the text received but not yet framed.
    pub(crate) fn clear(&mut self) {
        self.buffer.clear();
        self.start = 0;
        self.scanned = 0;
    }

    /// End of stream: terminate a final event that omitted its trailing blank
    /// line so [`Self::next_block`] can still return it.
    pub(crate) fn finish(&mut self) {
        if !self.pending().trim().is_empty() {
            self.buffer.push_str("\n\n");
        }
    }

    /// Encode one named event: `event: <name>\ndata: <json>\n\n`.
    pub(crate) fn encode(event_name: &str, payload: &serde_json::Value) -> bytes::Bytes {
        bytes::Bytes::from(format!(
            "event: {event_name}\ndata: {}\n\n",
            serde_json::to_string(payload).unwrap_or_default()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{append_utf8_safe, strip_sse_field, Codec};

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
    fn codec_supports_lf_delimiters() {
        let mut codec = Codec::from_text("data: {\"ok\":true}\n\nrest");

        assert_eq!(codec.next_block(), Some("data: {\"ok\":true}".to_string()));
        assert_eq!(codec.pending(), "rest");
    }

    #[test]
    fn codec_supports_crlf_delimiters() {
        let mut codec = Codec::from_text("data: {\"ok\":true}\r\n\r\nrest");

        assert_eq!(codec.next_block(), Some("data: {\"ok\":true}".to_string()));
        assert_eq!(codec.pending(), "rest");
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

    #[test]
    fn codec_frames_split_utf8_and_unterminated_final_event() {
        let mut codec = super::Codec::default();
        let input = "event: a\ndata: {\"t\":\"é\"}\n\ndata: 1\ndata: 2\n\nevent: last\ndata: x";
        let bytes = input.as_bytes();
        // Split inside the two-byte "é".
        let split = input.find('é').unwrap() + 1;
        codec.push(&bytes[..split]);
        assert_eq!(codec.next_block(), None);
        codec.push(&bytes[split..]);
        let first = super::SseFrame::parse(&codec.next_block().unwrap());
        assert_eq!(first.event.as_deref(), Some("a"));
        assert_eq!(first.data().as_deref(), Some("{\"t\":\"é\"}"));
        let second = super::SseFrame::parse(&codec.next_block().unwrap());
        assert_eq!(second.event, None);
        assert_eq!(second.data_lines, ["1", "2"]);
        assert_eq!(second.data().as_deref(), Some("1\n2"));
        assert_eq!(codec.next_block(), None);
        assert_eq!(codec.pending(), "event: last\ndata: x");
        codec.finish();
        let last = super::SseFrame::parse(&codec.next_block().unwrap());
        assert_eq!(last.event.as_deref(), Some("last"));
        assert_eq!(super::SseFrame::parse("id: 1").data(), None);
    }

    #[test]
    fn codec_encodes_named_events() {
        let bytes =
            super::Codec::encode("message_stop", &serde_json::json!({"type": "message_stop"}));
        assert_eq!(
            &bytes[..],
            b"event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
        );
    }

    /// The pre-PERF-06 framing, kept as the reference for equivalence tests.
    fn reference_take(buffer: &mut String) -> Option<String> {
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

    // PERF-06: the incremental codec frames exactly like the old
    // whole-buffer scan, however the input is split into chunks.
    #[test]
    fn codec_matches_reference_framing_for_any_chunking() {
        let input = "event: a\r\ndata: 1\r\n\r\ndata: 2\n\n\n\ndata: x\r\n\n\r\ndata: 你好\r\n\r\n\
                     data: \r\r\n\n:comment\n\ndata: tail";
        let mut reference = input.to_string();
        let mut expected = Vec::new();
        while let Some(block) = reference_take(&mut reference) {
            expected.push(block);
        }
        let bytes = input.as_bytes();
        for chunk in 1..=bytes.len() {
            let mut codec = super::Codec::default();
            let mut got = Vec::new();
            for part in bytes.chunks(chunk) {
                codec.push(part);
                while let Some(block) = codec.next_block() {
                    got.push(block);
                }
            }
            assert_eq!(got, expected, "chunk size {chunk}");
            assert_eq!(codec.pending(), reference, "chunk size {chunk}");
        }
        // A whole buffered body frames the same way.
        let mut whole = Codec::from_text(input);
        let mut single = Vec::new();
        while let Some(block) = whole.next_block() {
            single.push(block);
        }
        assert_eq!(single, expected);
    }

    fn decode_all(body: &[u8], chunk: usize) -> (usize, std::time::Duration) {
        let started = std::time::Instant::now();
        let mut codec = super::Codec::default();
        let mut blocks = 0;
        for part in body.chunks(chunk) {
            codec.push(part);
            while codec.next_block().is_some() {
                blocks += 1;
            }
        }
        (blocks, started.elapsed())
    }

    // PERF-06 AC: a 1 MB SSE body decodes in linear time — whether it arrives
    // in one piece (many events per push) or byte by byte inside one huge
    // event. Doubling the input must not quadruple the time.
    #[test]
    fn codec_decodes_large_bodies_in_linear_time() {
        let event = "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"hello\"}}\n\n";
        let one_mb = event.repeat((1 << 20) / event.len());
        let two_mb = one_mb.repeat(2);
        let (n1, _) = decode_all(one_mb.as_bytes(), one_mb.len());
        let (n2, _) = decode_all(two_mb.as_bytes(), two_mb.len());
        assert_eq!(n2, 2 * n1);

        let best = |body: &str, chunk: usize| {
            (0..3)
                .map(|_| decode_all(body.as_bytes(), chunk).1)
                .min()
                .unwrap_or_default()
        };
        // Many events per push.
        let (t1, t2) = (best(&one_mb, one_mb.len()), best(&two_mb, two_mb.len()));
        println!("1 MB in one chunk: {t1:?}; 2 MB: {t2:?}");
        assert!(
            t2 < t1 * 3 + std::time::Duration::from_millis(20),
            "{t1:?} vs {t2:?}"
        );
        // One huge event delivered in small chunks.
        let huge_1 = format!("data: {}\n\n", "x".repeat(1 << 20));
        let huge_2 = format!("data: {}\n\n", "x".repeat(2 << 20));
        let (t1, t2) = (best(&huge_1, 64), best(&huge_2, 64));
        println!("1 MB event in 64-byte chunks: {t1:?}; 2 MB: {t2:?}");
        assert!(
            t2 < t1 * 3 + std::time::Duration::from_millis(20),
            "{t1:?} vs {t2:?}"
        );
    }

    #[test]
    fn codec_caps_unframed_text() {
        let mut codec = super::Codec::default();
        let chunk = vec![b'x'; 1 << 20];
        for _ in 0..=(super::MAX_SSE_PENDING >> 20) {
            codec.push(&chunk);
        }
        assert!(codec.overflowed());
        assert!(codec.pending().len() <= super::MAX_SSE_PENDING);
        codec.push(b"data: ok\n\n");
        assert_eq!(codec.next_block().as_deref(), Some("data: ok"));
    }
}

#[cfg(test)]
mod bridge_perf_tests;
