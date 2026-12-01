/// 取 SSE 字段值：`field: value` 或 `field:value`（PRX-20 step 3）。
///
/// 逐段 `strip_prefix`，不再为每一行 `format!` 两个临时字符串——
/// 长流里每个 chunk 的每一行都会走到这里。
#[inline]
pub(crate) fn strip_sse_field<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(field)?.strip_prefix(':')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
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

/// 与 [`take_sse_block`] 相同，但记住上次已扫描到的位置（PRX-20）。
///
/// 一个很大的事件分成许多小块到达时，`take_sse_block` 每次都从缓冲区开头查找
/// 分隔符，总耗时随事件大小平方增长。这里只从 `scanned - 3` 开始找（分隔符可能
/// 跨块），找到后清零；找不到时把 `scanned` 记为当前长度。
#[inline]
pub(crate) fn take_sse_block_resume(buffer: &mut String, scanned: &mut usize) -> Option<String> {
    let mut start = scanned.saturating_sub(3).min(buffer.len());
    while !buffer.is_char_boundary(start) {
        start -= 1;
    }
    let tail = &buffer[start..];
    let best = [("\r\n\r\n", 4usize), ("\n\n", 2usize)]
        .into_iter()
        .filter_map(|(delimiter, len)| tail.find(delimiter).map(|pos| (start + pos, len)))
        .min_by_key(|(pos, _)| *pos);
    match best {
        Some((pos, len)) => {
            let block = buffer[..pos].to_string();
            buffer.drain(..pos + len);
            *scanned = 0;
            Some(block)
        }
        None => {
            *scanned = buffer.len();
            None
        }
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

/// 一个 SSE 事件：可选的 `event:` 名与一行 `data:` 负载（REF-13 codec 的流式单位）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

impl SseEvent {
    pub(crate) fn named(event: &str, data: String) -> Self {
        Self {
            event: Some(event.to_string()),
            data,
        }
    }

    /// 把一个 SSE 块拆成事件：块内每一行 `data:` 各算一个事件（与既有桥接逐行
    /// 处理 `data:` 的行为一致），共享块里的 `event:` 名。
    pub(crate) fn parse_block(block: &str) -> Vec<Self> {
        let event = block
            .lines()
            .find_map(|line| strip_sse_field(line, "event"))
            .map(str::to_string);
        block
            .lines()
            .filter_map(|line| strip_sse_field(line, "data"))
            .map(|data| Self {
                event: event.clone(),
                data: data.to_string(),
            })
            .collect()
    }

    /// 把整个 SSE 块解析成一个事件：多行 `data:` 以 `\n` 拼接，`event:` 取最后
    /// 一行（去掉首尾空白）。块里没有 `data:` 行时返回 `None`。
    /// Codex 两条流式桥接按这种块语义解析上游。
    pub(crate) fn from_block(block: &str) -> Option<Self> {
        let mut event = None;
        let mut data: Vec<&str> = Vec::new();
        for line in block.lines() {
            if let Some(name) = strip_sse_field(line, "event") {
                event = Some(name.trim().to_string());
            }
            if let Some(chunk) = strip_sse_field(line, "data") {
                data.push(chunk);
            }
        }
        (!data.is_empty()).then(|| Self {
            event,
            data: data.join("\n"),
        })
    }

    /// 序列化为线格式（`event: …\ndata: …\n\n`）
    pub(crate) fn to_wire(&self) -> String {
        match &self.event {
            Some(event) => format!("event: {event}\ndata: {}\n\n", self.data),
            None => format!("data: {}\n\n", self.data),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        append_utf8_safe, strip_sse_field, take_sse_block, take_sse_block_resume, SseEvent,
    };

    #[test]
    fn sse_event_block_round_trip() {
        let events = SseEvent::parse_block("event: ping\ndata: {\"a\":1}\ndata:[DONE]");
        assert_eq!(
            events,
            vec![
                SseEvent::named("ping", "{\"a\":1}".into()),
                SseEvent::named("ping", "[DONE]".into()),
            ]
        );
        assert_eq!(events[0].to_wire(), "event: ping\ndata: {\"a\":1}\n\n");
        let bare = SseEvent {
            event: None,
            data: "x".into(),
        };
        assert_eq!(bare.to_wire(), "data: x\n\n");
        assert!(SseEvent::parse_block(": comment").is_empty());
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

    #[test]
    fn resumable_take_matches_take_and_finds_split_delimiters() {
        let mut buffer = String::new();
        let mut scanned = 0usize;
        buffer.push_str("data: a\r\n");
        assert_eq!(take_sse_block_resume(&mut buffer, &mut scanned), None);
        buffer.push_str("\r\ndata: b\n");
        assert_eq!(
            take_sse_block_resume(&mut buffer, &mut scanned).as_deref(),
            Some("data: a")
        );
        assert_eq!(take_sse_block_resume(&mut buffer, &mut scanned), None);
        buffer.push('\n');
        assert_eq!(
            take_sse_block_resume(&mut buffer, &mut scanned).as_deref(),
            Some("data: b")
        );
        assert!(buffer.is_empty());
    }

    #[test]
    fn resumable_take_is_linear_for_huge_events() {
        let mut buffer = String::new();
        let mut scanned = 0usize;
        let chunk = "x".repeat(4096);
        let started = std::time::Instant::now();
        for _ in 0..1280 {
            buffer.push_str(&chunk); // ~5 MB arriving in 4 KB chunks
            assert!(take_sse_block_resume(&mut buffer, &mut scanned).is_none());
        }
        buffer.push_str("\n\n");
        assert!(take_sse_block_resume(&mut buffer, &mut scanned).is_some());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}

#[cfg(test)]
mod strip_field_tests {
    use super::strip_sse_field;

    #[test]
    fn strip_sse_field_handles_both_spacings() {
        assert_eq!(
            strip_sse_field("data: {\"a\":1}", "data"),
            Some("{\"a\":1}")
        );
        assert_eq!(strip_sse_field("data:{}", "data"), Some("{}"));
        assert_eq!(strip_sse_field("event: ping", "event"), Some("ping"));
        // 只去掉一个空格（与旧实现一致）
        assert_eq!(strip_sse_field("data:  x", "data"), Some(" x"));
        assert_eq!(strip_sse_field("dataset: x", "data"), None);
        assert_eq!(strip_sse_field(": comment", "data"), None);
    }
}
