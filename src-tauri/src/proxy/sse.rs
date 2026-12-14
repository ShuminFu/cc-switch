#[inline]
pub(crate) fn strip_sse_field<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    line.strip_prefix(&format!("{field}: "))
        .or_else(|| line.strip_prefix(&format!("{field}:")))
}

/// SSE 事件名：优先取 `event:` 行，缺失时回退到 data 负载的 `type` 字段。
///
/// 部分网关只发 `data:` 行（事件类型仅在 JSON 的 `type` 中），两处 Responses
/// SSE 解析（转发层起流检查与非流聚合）共用此规则。
pub(crate) fn sse_event_name<'a>(
    named_event: Option<&'a str>,
    data: &'a serde_json::Value,
) -> &'a str {
    named_event
        .map(str::trim)
        .filter(|event| !event.is_empty())
        .or_else(|| data.get("type").and_then(serde_json::Value::as_str))
        .unwrap_or("")
}

/// Find the end of the first complete SSE block in `text[from..]`, scanning from
/// `scan` (an offset in `text`, `>= from`) because everything before it is known to hold
/// no delimiter.
///
/// Returns `(block_end, delimiter_len)` for the earliest `\n\n` or `\r\n\r\n`, or
/// `Err(resume)` with the offset to resume scanning from once more text arrives.
fn find_block_end(text: &str, from: usize, scan: usize) -> Result<(usize, usize), usize> {
    let bytes = text.as_bytes();
    let mut i = scan.max(from);
    while let Some(offset) = bytes[i..].iter().position(|&b| b == b'\n') {
        let nl = i + offset;
        match bytes.get(nl + 1) {
            None => return Err(nl),
            Some(b'\n') => return Ok((nl, 2)),
            Some(b'\r') => {
                if nl > from && bytes[nl - 1] == b'\r' {
                    match bytes.get(nl + 2) {
                        None => return Err(nl),
                        Some(b'\n') => return Ok((nl - 1, 4)),
                        Some(_) => {}
                    }
                }
            }
            Some(_) => {}
        }
        i = nl + 1;
    }
    Err(bytes.len())
}

/// One parsed SSE event (block): the `event:` name and the `data:` lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SseEvent {
    /// The (trimmed) value of the last `event:` line, if any.
    pub event: Option<String>,
    /// Every `data:` line in order, with the one optional leading space removed.
    pub data_lines: Vec<String>,
}

impl SseEvent {
    /// Parse one block. Field names must start the line (as the SSE spec requires).
    pub(crate) fn parse(block: &str) -> Self {
        Self::parse_lines(block, false)
    }

    /// Like [`SseEvent::parse`], but also accepts fields indented by whitespace, for
    /// sniffed bodies of mislabelled upstreams.
    pub(crate) fn parse_lenient(block: &str) -> Self {
        Self::parse_lines(block, true)
    }

    fn parse_lines(block: &str, lenient: bool) -> Self {
        let mut event = Self::default();
        for line in block.lines() {
            let line = if lenient { line.trim_start() } else { line };
            if let Some(name) = strip_sse_field(line, "event") {
                event.event = Some(name.trim().to_string());
            } else if let Some(data) = strip_sse_field(line, "data") {
                event.data_lines.push(data.to_string());
            }
        }
        event
    }

    /// `true` when the block carried at least one `data:` line.
    pub(crate) fn has_data(&self) -> bool {
        !self.data_lines.is_empty()
    }

    /// The data payload: the `data:` lines joined with `\n`, or `None` without any.
    pub(crate) fn data(&self) -> Option<String> {
        self.has_data().then(|| self.data_lines.join("\n"))
    }

    /// Whether the `event:` name equals `name` (ASCII case-insensitive).
    pub(crate) fn is_named(&self, name: &str) -> bool {
        self.event
            .as_deref()
            .is_some_and(|event| event.eq_ignore_ascii_case(name))
    }

    /// Event name with the `data.type` fallback, see [`sse_event_name`].
    pub(crate) fn name<'a>(&'a self, data: &'a serde_json::Value) -> &'a str {
        sse_event_name(self.event.as_deref(), data)
    }
}

/// Incremental, linear-time SSE decoder shared by every converter and aggregator.
///
/// Bytes are appended with [`SseDecoder::push`] (UTF-8 sequences split across chunks
/// are reassembled); complete blocks are taken with [`SseDecoder::next_block`] /
/// [`SseDecoder::next_event`]. Blocks end at the earliest `\n\n` or `\r\n\r\n`;
/// a leading BOM is dropped. Each byte is scanned once and consumed text is compacted
/// in amortised O(1), so one huge chunk holding thousands of events decodes in linear
/// time (the old `take_sse_block` re-scanned and shifted the whole buffer per event).
#[derive(Debug, Default)]
pub(crate) struct SseDecoder {
    buffer: String,
    /// Start of the unconsumed text in `buffer`.
    start: usize,
    /// Offset in `buffer` up to which no delimiter can start.
    scan: usize,
    utf8_remainder: Vec<u8>,
    bom_checked: bool,
    /// Bytes the delimiter search has advanced over (linear-time check in tests).
    #[cfg(test)]
    scanned_bytes: usize,
}

impl SseDecoder {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Decoder over a complete body (aggregators).
    pub(crate) fn from_body(body: &str) -> Self {
        let mut decoder = Self::new();
        decoder.push_str(body);
        decoder
    }

    /// Append raw upstream bytes.
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        self.compact();
        append_utf8_safe(&mut self.buffer, &mut self.utf8_remainder, bytes);
        self.strip_bom();
    }

    /// Append already-decoded text.
    pub(crate) fn push_str(&mut self, text: &str) {
        self.compact();
        self.buffer.push_str(text);
        self.strip_bom();
    }

    fn strip_bom(&mut self) {
        if self.bom_checked || self.buffer.is_empty() {
            return;
        }
        self.bom_checked = true;
        if self.buffer[self.start..].starts_with('\u{feff}') {
            self.start += '\u{feff}'.len_utf8();
            self.scan = self.scan.max(self.start);
        }
    }

    /// Drop consumed text once it dominates the buffer (amortised O(1) per byte).
    fn compact(&mut self) {
        if self.start > 0 && self.start * 2 >= self.buffer.len() {
            self.buffer.drain(..self.start);
            self.scan -= self.start;
            self.start = 0;
        }
    }

    /// Take the next complete block (delimiter removed), or `None` until more arrives.
    pub(crate) fn next_block(&mut self) -> Option<String> {
        match find_block_end(&self.buffer, self.start, self.scan) {
            Ok((end, delimiter_len)) => {
                #[cfg(test)]
                {
                    self.scanned_bytes += end + delimiter_len - self.scan;
                }
                let block = self.buffer[self.start..end].to_string();
                self.start = end + delimiter_len;
                self.scan = self.start;
                Some(block)
            }
            Err(resume) => {
                #[cfg(test)]
                {
                    self.scanned_bytes += resume - self.scan;
                }
                self.scan = resume;
                None
            }
        }
    }

    /// Take and parse the next complete block.
    pub(crate) fn next_event(&mut self) -> Option<SseEvent> {
        self.next_block().map(|block| SseEvent::parse(&block))
    }

    /// Text received but not yet part of a complete block.
    pub(crate) fn pending(&self) -> &str {
        &self.buffer[self.start..]
    }

    /// Take the unterminated tail (a final event whose blank line never came).
    pub(crate) fn take_remaining(&mut self) -> String {
        let rest = self.buffer[self.start..].to_string();
        self.buffer.clear();
        self.start = 0;
        self.scan = 0;
        rest
    }

    /// Parse the unterminated tail as a last event, if it holds anything.
    pub(crate) fn finish(&mut self) -> Option<SseEvent> {
        let rest = self.take_remaining();
        (!rest.trim().is_empty()).then(|| SseEvent::parse(&rest))
    }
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
    use super::{append_utf8_safe, strip_sse_field, SseDecoder, SseEvent};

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

    fn blocks(decoder: &mut SseDecoder) -> Vec<String> {
        std::iter::from_fn(|| decoder.next_block()).collect()
    }

    #[test]
    fn decoder_supports_lf_delimiters() {
        let mut decoder = SseDecoder::from_body("data: {\"ok\":true}\n\nrest");
        assert_eq!(blocks(&mut decoder), ["data: {\"ok\":true}"]);
        assert_eq!(decoder.pending(), "rest");
    }

    #[test]
    fn decoder_supports_crlf_delimiters() {
        let mut decoder = SseDecoder::from_body("event: a\r\ndata: 1\r\n\r\ndata: 2\r\n\r\nrest");
        let events: Vec<SseEvent> = std::iter::from_fn(|| decoder.next_event()).collect();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event.as_deref(), Some("a"));
        assert_eq!(events[0].data().as_deref(), Some("1"));
        assert_eq!(events[1].data().as_deref(), Some("2"));
        assert_eq!(decoder.pending(), "rest");
    }

    #[test]
    fn decoder_takes_the_earliest_of_mixed_delimiters() {
        let mut decoder = SseDecoder::from_body("data: a\r\n\r\ndata: b\n\ndata: c\r\n\n");
        assert_eq!(blocks(&mut decoder), ["data: a", "data: b", "data: c\r"]);
    }

    #[test]
    fn decoder_finds_delimiters_split_across_chunks() {
        let mut decoder = SseDecoder::new();
        for piece in ["data: 1\r", "\n", "\r", "\ndata: 2\n", "\n"] {
            decoder.push(piece.as_bytes());
        }
        assert_eq!(blocks(&mut decoder), ["data: 1", "data: 2"]);
    }

    #[test]
    fn decoder_strips_a_leading_bom_even_when_split() {
        let body = "\u{feff}data: {\"a\":1}\n\n".as_bytes();
        let mut decoder = SseDecoder::new();
        decoder.push(&body[..1]);
        decoder.push(&body[1..]);
        let event = decoder.next_event().unwrap();
        assert_eq!(event.data().as_deref(), Some("{\"a\":1}"));
    }

    #[test]
    fn decoder_returns_a_final_event_without_trailing_blank_line() {
        let mut decoder = SseDecoder::from_body("data: 1\n\nevent: done\ndata: 2\n");
        assert_eq!(decoder.next_event().unwrap().data().as_deref(), Some("1"));
        assert!(
            decoder.next_event().is_none(),
            "the tail is not a complete block"
        );
        let last = decoder.finish().unwrap();
        assert_eq!(last.event.as_deref(), Some("done"));
        assert_eq!(last.data().as_deref(), Some("2"));
        assert!(decoder.finish().is_none());
    }

    #[test]
    fn decoder_joins_multi_line_data() {
        let mut decoder =
            SseDecoder::from_body("event: message\ndata: {\"a\":\ndata:1}\nid: 7\n: comment\n\n");
        let event = decoder.next_event().unwrap();
        assert_eq!(event.data_lines, ["{\"a\":", "1}"]);
        assert_eq!(event.data().as_deref(), Some("{\"a\":\n1}"));
        assert!(event.is_named("MESSAGE"));
    }

    #[test]
    fn lenient_parse_accepts_indented_fields() {
        let block = "  event: x\n  data: 1";
        assert!(!SseEvent::parse(block).has_data());
        let event = SseEvent::parse_lenient(block);
        assert_eq!(event.event.as_deref(), Some("x"));
        assert_eq!(event.data().as_deref(), Some("1"));
    }

    /// 5 MB in one chunk holding 50,000 events decodes in linear time: the delimiter
    /// search advances over each byte once (operation count), and the run stays far
    /// under a generous time limit that a per-event re-scan of the buffer would blow.
    #[test]
    fn decoder_is_linear_on_one_huge_chunk() {
        const EVENTS: usize = 50_000;
        let payload = "x".repeat(90);
        let event = format!("data: {{\"p\":\"{payload}\"}}\n\n");
        let body = event.repeat(EVENTS);
        assert!(body.len() >= 5_000_000);

        let started = std::time::Instant::now();
        let mut decoder = SseDecoder::new();
        decoder.push(body.as_bytes());
        let mut count = 0usize;
        let mut decoded_bytes = 0usize;
        while let Some(event) = decoder.next_event() {
            decoded_bytes += event.data_lines[0].len();
            count += 1;
        }
        let elapsed = started.elapsed();

        assert_eq!(count, EVENTS);
        assert_eq!(decoded_bytes, EVENTS * (event.len() - "data: \n\n".len()));
        assert!(decoder.pending().is_empty());
        assert!(
            decoder.scanned_bytes <= body.len(),
            "scanned {} bytes for a {} byte body",
            decoder.scanned_bytes,
            body.len()
        );
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "decoding took {elapsed:?}"
        );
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
