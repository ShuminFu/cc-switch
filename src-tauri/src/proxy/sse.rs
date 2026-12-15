use bytes::{Bytes, BytesMut};

/// Encode one SSE frame `event: {name}\ndata: {json}\n\n` (PERF-18).
///
/// The JSON is serialized straight into the frame buffer: one allocation per
/// event instead of a JSON `String` plus a `format!` copy. The bytes are
/// identical to `format!("event: {name}\ndata: {}\n\n", to_string(payload))`.
pub(crate) fn encode_event<T: serde::Serialize + ?Sized>(name: &str, payload: &T) -> Bytes {
    let mut buf = Vec::with_capacity(name.len() + 128);
    buf.extend_from_slice(b"event: ");
    buf.extend_from_slice(name.as_bytes());
    buf.extend_from_slice(b"\ndata: ");
    // `to_string(..).unwrap_or_default()` wrote nothing on error; keep that.
    let before = buf.len();
    if serde_json::to_writer(&mut buf, payload).is_err() {
        buf.truncate(before);
    }
    buf.extend_from_slice(b"\n\n");
    Bytes::from(buf)
}

/// Encode one data-only SSE frame `data: {json}\n\n`.
pub(crate) fn encode_data<T: serde::Serialize + ?Sized>(payload: &T) -> Bytes {
    let mut buf = b"data: ".to_vec();
    if serde_json::to_writer(&mut buf, payload).is_err() {
        buf.truncate(6);
    }
    buf.extend_from_slice(b"\n\n");
    Bytes::from(buf)
}

/// Strip an SSE field prefix (`field: value` or `field:value`) without allocating.
#[inline]
pub(crate) fn strip_sse_field<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(field)?.strip_prefix(':')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

/// Locate the first SSE event delimiter (`\n\n`, `\r\n\r\n` or a bare-CR
/// `\r\r`, whichever starts first) in one pass. Returns
/// `(block_end, delimiter_len)`.
#[inline]
fn find_sse_delimiter(bytes: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i < bytes.len() {
        let rel = bytes[i..].iter().position(|&b| b == b'\n' || b == b'\r')?;
        let at = i + rel;
        match (bytes[at], bytes.get(at + 1)) {
            (b'\n', Some(b'\n')) => return Some((at, 2)),
            (b'\n', Some(b'\r'))
                if at >= 1 && bytes[at - 1] == b'\r' && bytes.get(at + 2) == Some(&b'\n') =>
            {
                return Some((at - 1, 4));
            }
            // Bare CR line endings (B2-24): an empty line is `\r\r`.
            (b'\r', Some(b'\r')) => return Some((at, 2)),
            _ => i = at + 1,
        }
    }
    None
}

/// One parsed SSE event: the `event:` name and the `data:` payloads.
///
/// This is the proxy's single SSE field parser (CCS-055). Lines end at `\r\n`,
/// `\n` or a bare `\r`; `:` comment lines and unknown fields are ignored.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct SseEvent<'a> {
    pub event: Option<&'a str>,
    data_lines: Vec<&'a str>,
}

impl<'a> SseEvent<'a> {
    /// Parse one block (as returned by [`SseBlockBuffer::next_block`] or
    /// [`take_sse_block`]).
    pub(crate) fn parse(block: &'a str) -> Self {
        let mut event = Self::default();
        for line in block.split(['\n', '\r']) {
            // Indented field lines are tolerated (gateways that pretty-print).
            let line = line.trim_start();
            if let Some(name) = strip_sse_field(line, "event") {
                event.event = Some(name.trim());
            } else if let Some(data) = strip_sse_field(line, "data") {
                event.data_lines.push(data);
            }
        }
        event
    }

    /// The event's data lines joined with `\n` per the SSE spec; `None` when
    /// the block has no `data:` line.
    pub(crate) fn data(&self) -> Option<String> {
        (!self.data_lines.is_empty()).then(|| self.data_lines.join("\n"))
    }

    /// The event's data payloads.
    ///
    /// Per the SSE spec a block's `data:` lines join with `\n` into one payload
    /// (a pretty-printed JSON object spread over several lines). Some gateways
    /// instead put several complete JSON chunks in one block, one per `data:`
    /// line; when the joined text is not valid JSON but every line is (or is
    /// `[DONE]`), each line is returned as its own payload.
    pub(crate) fn data_payloads(&self) -> Vec<std::borrow::Cow<'a, str>> {
        use std::borrow::Cow;
        let lines: Vec<&'a str> = self
            .data_lines
            .iter()
            .copied()
            .filter(|line| !line.trim().is_empty())
            .collect();
        match lines.as_slice() {
            [] => Vec::new(),
            [single] => vec![Cow::Borrowed(*single)],
            _ => {
                let joined = self.data_lines.join("\n");
                let is_payload = |text: &str| {
                    text.trim() == "[DONE]"
                        || serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
                };
                if !is_payload(&joined) && lines.iter().all(|line| is_payload(line)) {
                    lines.into_iter().map(Cow::Borrowed).collect()
                } else {
                    vec![Cow::Owned(joined)]
                }
            }
        }
    }
}

/// Wrap an upstream body that should be an SSE stream (CCS-055):
///
/// - At a clean EOF a blank line is appended, so a final event the upstream
///   did not terminate is still parsed by the block splitter.
/// - A body whose first non-blank byte is `{` is a plain JSON document (a
///   gateway that ignored `stream: true`). It is buffered to EOF and replaced
///   by `replay_json(value)`, which renders it as equivalent SSE events.
///   A body that is not valid JSON passes through unchanged.
pub(crate) fn normalize_sse_body<E>(
    stream: impl futures::Stream<Item = Result<Bytes, E>> + Send + 'static,
    replay_json: fn(serde_json::Value) -> Bytes,
) -> impl futures::Stream<Item = Result<Bytes, E>> + Send + 'static
where
    E: Send + 'static,
{
    use futures::StreamExt;
    /// A JSON body larger than this is passed through rather than buffered.
    const MAX_JSON_BODY_BYTES: usize = 64 * 1024 * 1024;

    async_stream::stream! {
        // None: only whitespace so far; Some(true): JSON body; Some(false): SSE.
        let mut is_json: Option<bool> = None;
        let mut held = BytesMut::new();
        tokio::pin!(stream);
        while let Some(item) = stream.next().await {
            let bytes = match item {
                Ok(bytes) => bytes,
                Err(e) => {
                    if !held.is_empty() {
                        yield Ok(held.split().freeze());
                    }
                    yield Err(e);
                    return;
                }
            };
            match is_json {
                Some(false) => {
                    yield Ok(bytes);
                    continue;
                }
                Some(true) => held.extend_from_slice(&bytes),
                None => {
                    held.extend_from_slice(&bytes);
                    is_json = held
                        .iter()
                        .find(|b| !b.is_ascii_whitespace())
                        .map(|first| *first == b'{');
                    if is_json == Some(false) {
                        yield Ok(held.split().freeze());
                        continue;
                    }
                }
            }
            if is_json == Some(true) && held.len() > MAX_JSON_BODY_BYTES {
                is_json = Some(false);
                yield Ok(held.split().freeze());
            }
        }
        if is_json == Some(true) {
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&held) {
                log::warn!("[SSE] upstream answered a streaming request with a JSON body; replaying it as SSE events");
                yield Ok(replay_json(value));
                return;
            }
        }
        if !held.is_empty() {
            yield Ok(held.split().freeze());
        }
        yield Ok(Bytes::from_static(b"\n\n"));
    }
}

#[inline]
pub(crate) fn take_sse_block(buffer: &mut String) -> Option<String> {
    let (pos, len) = find_sse_delimiter(buffer.as_bytes(), 0)?;
    // Both delimiters are ASCII, so `pos` and `pos + len` are char boundaries.
    let rest = buffer.split_off(pos + len);
    let mut block = std::mem::replace(buffer, rest);
    block.truncate(pos);
    Some(block)
}

/// Allocation-light SSE block splitter over raw bytes.
///
/// Chunks are appended to a `BytesMut`; complete blocks are split off the front
/// with `split_to` (O(1), no memmove of the remaining bytes), and a scan cursor
/// avoids rescanning a partial block on every chunk. Blocks always end at an
/// ASCII delimiter, so a multi-byte UTF-8 character can never straddle two
/// blocks and no UTF-8 remainder bookkeeping is needed.
#[derive(Debug, Default)]
pub(crate) struct SseBlockBuffer {
    buf: BytesMut,
    scan_from: usize,
}

impl SseBlockBuffer {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn push(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
    }

    /// Next complete block (without its delimiter), if any.
    pub(crate) fn next_block(&mut self) -> Option<Bytes> {
        match find_sse_delimiter(&self.buf, self.scan_from) {
            Some((pos, len)) => {
                let mut block = self.buf.split_to(pos + len);
                block.truncate(pos);
                self.scan_from = 0;
                Some(block.freeze())
            }
            None => {
                // A delimiter is at most 4 bytes; keep enough overlap to find one
                // that is completed by the next chunk.
                self.scan_from = self.buf.len().saturating_sub(3);
                None
            }
        }
    }

    /// Bytes buffered after the last complete block.
    #[cfg(test)]
    pub(crate) fn remaining(&self) -> &[u8] {
        &self.buf
    }

    /// At upstream EOF: the final event that was not followed by a blank line,
    /// if any non-blank bytes are left (CCS-055). Empties the buffer.
    pub(crate) fn finish(&mut self) -> Option<Bytes> {
        self.scan_from = 0;
        let rest = self.buf.split().freeze();
        (!rest.iter().all(u8::is_ascii_whitespace)).then_some(rest)
    }

    /// Number of bytes buffered after the last complete block.
    pub(crate) fn pending_len(&self) -> usize {
        self.buf.len()
    }

    /// Drop everything buffered (used when inspection is abandoned).
    pub(crate) fn clear(&mut self) {
        self.buf.clear();
        self.scan_from = 0;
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
    use super::{
        append_utf8_safe, normalize_sse_body, strip_sse_field, take_sse_block, SseBlockBuffer,
        SseEvent,
    };
    use bytes::Bytes;
    use futures::StreamExt;

    #[test]
    fn encode_event_is_byte_identical_to_the_format_based_frame() {
        let payloads = [
            serde_json::json!({"type": "content_block_delta", "index": 0,
                "delta": {"type": "text_delta", "text": "héllo \"quoted\"\n世界"}}),
            serde_json::json!({"type": "message_stop"}),
            serde_json::json!(null),
        ];
        for payload in &payloads {
            let old = format!(
                "event: content_block_delta\ndata: {}\n\n",
                serde_json::to_string(payload).unwrap_or_default()
            );
            let new = super::encode_event("content_block_delta", payload);
            assert_eq!(new.as_ref(), old.as_bytes());
        }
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

    #[test]
    fn take_sse_block_picks_the_earliest_delimiter() {
        let mut buffer = "a\r\n\r\nb\n\nc".to_string();
        assert_eq!(take_sse_block(&mut buffer), Some("a".to_string()));
        assert_eq!(take_sse_block(&mut buffer), Some("b".to_string()));
        assert_eq!(take_sse_block(&mut buffer), None);
        assert_eq!(buffer, "c");

        // `\r\n\n` ends at the `\n\n`, leaving the `\r` in the block (as before).
        let mut buffer = "x\r\n\nrest".to_string();
        assert_eq!(take_sse_block(&mut buffer), Some("x\r".to_string()));
        assert_eq!(buffer, "rest");
    }

    #[test]
    fn strip_sse_field_requires_exact_field_name() {
        assert_eq!(strip_sse_field("data", "data"), None);
        assert_eq!(strip_sse_field("database: x", "data"), None);
        assert_eq!(strip_sse_field("data:", "data"), Some(""));
        assert_eq!(strip_sse_field("data:  two", "data"), Some(" two"));
    }

    #[test]
    fn block_buffer_splits_across_arbitrary_chunk_boundaries() {
        let stream = "event: a\ndata: {\"t\":\"你好\"}\n\nevent: b\r\ndata: 2\r\n\r\ndata: tail";
        let bytes = stream.as_bytes();
        for chunk_size in 1..=bytes.len() {
            let mut buffer = SseBlockBuffer::new();
            let mut blocks = Vec::new();
            for chunk in bytes.chunks(chunk_size) {
                buffer.push(chunk);
                while let Some(block) = buffer.next_block() {
                    blocks.push(String::from_utf8(block.to_vec()).unwrap());
                }
            }
            assert_eq!(
                blocks,
                vec![
                    "event: a\ndata: {\"t\":\"你好\"}".to_string(),
                    "event: b\r\ndata: 2".to_string()
                ],
                "chunk_size={chunk_size}"
            );
            assert_eq!(buffer.remaining(), b"data: tail");
        }
    }

    // ------------------------------------------------------------------
    // CCS-055: one event parser, bare CR, EOF flush, JSON replay
    // ------------------------------------------------------------------

    #[test]
    fn bare_cr_blank_line_ends_a_block() {
        let mut buffer = "data: 1\r\rdata: 2\r\r".to_string();
        assert_eq!(take_sse_block(&mut buffer), Some("data: 1".to_string()));
        assert_eq!(take_sse_block(&mut buffer), Some("data: 2".to_string()));
        assert_eq!(buffer, "");

        let mut blocks = SseBlockBuffer::new();
        blocks.push(b"event: a\rdata: {}\r");
        assert!(blocks.next_block().is_none());
        blocks.push(b"\rrest");
        assert_eq!(
            blocks.next_block().as_deref(),
            Some(&b"event: a\rdata: {}"[..])
        );
    }

    #[test]
    fn sse_event_parses_fields_on_any_line_ending() {
        let event = SseEvent::parse(": comment\revent: error\r\nid: 7\ndata: {\"a\":1}");
        assert_eq!(event.event, Some("error"));
        assert_eq!(event.data_payloads(), vec!["{\"a\":1}"]);
        assert!(SseEvent::parse("event: ping").data_payloads().is_empty());
    }

    #[test]
    fn sse_event_joins_multi_line_data_per_spec() {
        let event = SseEvent::parse("data: {\"a\":\ndata: 1}");
        assert_eq!(event.data_payloads(), vec!["{\"a\":\n1}"]);
    }

    #[test]
    fn sse_event_keeps_one_json_chunk_per_data_line() {
        // Non-compliant gateways: several complete chunks in one block.
        let event = SseEvent::parse("data: {\"a\":1}\ndata: {\"b\":2}\ndata: [DONE]");
        assert_eq!(
            event.data_payloads(),
            vec!["{\"a\":1}", "{\"b\":2}", "[DONE]"]
        );
    }

    #[test]
    fn block_buffer_finish_returns_the_unterminated_tail() {
        let mut buffer = SseBlockBuffer::new();
        buffer.push(b"data: 1\n\ndata: {\"type\":\"response.completed\"}\n");
        assert_eq!(buffer.next_block().as_deref(), Some(&b"data: 1"[..]));
        assert!(buffer.next_block().is_none());
        assert_eq!(
            buffer.finish().as_deref(),
            Some(&b"data: {\"type\":\"response.completed\"}\n"[..])
        );
        assert_eq!(buffer.pending_len(), 0);
        buffer.push(b" \r\n");
        assert!(buffer.finish().is_none(), "blank tail is not an event");
    }

    fn replay_marker(value: serde_json::Value) -> Bytes {
        Bytes::from(format!("replayed:{value}"))
    }

    async fn normalize(chunks: Vec<&'static str>) -> String {
        let upstream = futures::stream::iter(
            chunks
                .into_iter()
                .map(|c| Ok::<_, std::io::Error>(Bytes::from_static(c.as_bytes()))),
        );
        let out: Vec<_> = normalize_sse_body(upstream, replay_marker).collect().await;
        out.into_iter()
            .map(|b| String::from_utf8(b.unwrap().to_vec()).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn normalize_appends_a_blank_line_at_eof() {
        assert_eq!(
            normalize(vec!["data: 1\n\n", "data: 2"]).await,
            "data: 1\n\ndata: 2\n\n"
        );
    }

    #[tokio::test]
    async fn normalize_replays_a_json_body() {
        assert_eq!(
            normalize(vec!["\n  {\"id\":", "1}"]).await,
            "replayed:{\"id\":1}"
        );
        // Not valid JSON: passed through for the converter to report.
        assert_eq!(normalize(vec!["{\"id\":"]).await, "{\"id\":\n\n");
    }

    #[tokio::test]
    async fn normalize_passes_errors_through_without_a_terminator() {
        let upstream = futures::stream::iter(vec![
            Ok(Bytes::from_static(b"data: 1")),
            Err(std::io::Error::other("reset")),
        ]);
        let out: Vec<_> = normalize_sse_body(upstream, replay_marker).collect().await;
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].as_ref().unwrap().as_ref(), b"data: 1");
        assert!(out[1].is_err());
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
