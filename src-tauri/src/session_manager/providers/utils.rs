use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use chrono::{DateTime, FixedOffset};
use serde_json::Value;

/// Maximum number of characters for session titles (shared across providers).
pub const TITLE_MAX_CHARS: usize = 80;

/// Files smaller than this are read in one go; it is also the initial tail window.
const TAIL_WINDOW_BYTES: u64 = 16_384;

/// Upper bound for the tail window. The window only grows past
/// [`TAIL_WINDOW_BYTES`] while it holds no complete line at all (e.g. a huge
/// final tool-result line), and never beyond this many bytes.
const MAX_TAIL_WINDOW_BYTES: u64 = 4 * 1024 * 1024;

/// Read the first `head_n` lines and last `tail_n` lines from a file.
///
/// Lines are split on raw `\n` bytes (a trailing `\r` is stripped) and decoded
/// lossily, so a line with invalid UTF-8 — or a tail window that starts in the
/// middle of a multi-byte character — never hides the lines around it. Empty
/// lines are dropped.
///
/// For small files (< 16 KB), reads all bytes once to avoid unnecessary seeking.
pub fn read_head_tail_lines(
    path: &Path,
    head_n: usize,
    tail_n: usize,
) -> io::Result<(Vec<String>, Vec<String>)> {
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();

    // For small files, read all bytes once and split
    if file_len < TAIL_WINDOW_BYTES {
        let mut bytes = Vec::with_capacity(file_len as usize);
        file.read_to_end(&mut bytes)?;
        let all = split_lines_lossy(&bytes);
        let head = all.iter().take(head_n).cloned().collect();
        let skip = all.len().saturating_sub(tail_n);
        let tail = all.into_iter().skip(skip).collect();
        return Ok((head, tail));
    }

    // Read head lines from the beginning
    let head = read_head_lines(BufReader::new(&file), head_n)?;

    // Read tail lines from the end (seeks absolutely, so the head reader's
    // buffering does not matter)
    let (tail, _bytes_read) = read_tail_lines(&mut file, file_len, tail_n)?;

    Ok((head, tail))
}

/// Strip one trailing `\r` and decode lossily; `None` for empty lines.
fn decode_line(raw: &[u8]) -> Option<String> {
    let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
    if raw.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(raw).into_owned())
}

/// Split raw bytes on `\n` into non-empty, lossily decoded lines.
fn split_lines_lossy(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|b| *b == b'\n')
        .filter_map(decode_line)
        .collect()
}

/// Read up to `head_n` non-empty lines from the start of `reader`.
fn read_head_lines(mut reader: impl BufRead, head_n: usize) -> io::Result<Vec<String>> {
    let mut head = Vec::with_capacity(head_n);
    let mut buf = Vec::new();
    while head.len() < head_n {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let raw = buf.strip_suffix(b"\n").unwrap_or(&buf);
        if let Some(line) = decode_line(raw) {
            head.push(line);
        }
    }
    Ok(head)
}

/// Read the last `tail_n` non-empty lines of a stream of `len` bytes.
///
/// Starts with a 16 KiB window at the end of the stream. The first segment of
/// the window is dropped when the window does not start at offset 0, because
/// it is (most likely) the partial end of an earlier line. The window doubles
/// only while it contains **zero** complete lines, up to `min(len, 4 MiB)`; it
/// is never grown just to satisfy `tail_n`, so the common case reads exactly
/// one 16 KiB window.
///
/// Returns the lines and the number of bytes read (for tests asserting IO).
fn read_tail_lines(
    file: &mut (impl Read + Seek),
    len: u64,
    tail_n: usize,
) -> io::Result<(Vec<String>, u64)> {
    let max_window = len.min(MAX_TAIL_WINDOW_BYTES);
    let mut window = TAIL_WINDOW_BYTES.min(max_window);
    // Bytes of [len - window, len), grown by prepending when the window doubles.
    let mut buf: Vec<u8> = Vec::new();
    let mut bytes_read: u64 = 0;

    loop {
        let start = len - window;
        let already = buf.len() as u64;
        let missing = window - already;
        if missing > 0 {
            file.seek(SeekFrom::Start(start))?;
            let mut chunk = Vec::with_capacity(missing as usize);
            file.by_ref().take(missing).read_to_end(&mut chunk)?;
            if (chunk.len() as u64) < missing {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "file shrank while reading session tail",
                ));
            }
            bytes_read += chunk.len() as u64;
            chunk.extend_from_slice(&buf);
            buf = chunk;
        }

        let mut segments = buf.split(|b| *b == b'\n');
        if start > 0 {
            // Partial end of a line that started before the window.
            segments.next();
        }
        let lines: Vec<&[u8]> = segments
            .map(|seg| seg.strip_suffix(b"\r").unwrap_or(seg))
            .filter(|seg| !seg.is_empty())
            .collect();

        if !lines.is_empty() || window >= max_window {
            let skip = lines.len().saturating_sub(tail_n);
            let tail = lines
                .into_iter()
                .skip(skip)
                .map(|seg| String::from_utf8_lossy(seg).into_owned())
                .collect();
            return Ok((tail, bytes_read));
        }

        window = window.saturating_mul(2).min(max_window);
    }
}

pub fn parse_timestamp_to_ms(value: &Value) -> Option<i64> {
    // Integer: milliseconds (>1e12) or seconds
    if let Some(n) = value.as_i64() {
        return Some(if n > 1_000_000_000_000 { n } else { n * 1000 });
    }
    if let Some(n) = value.as_f64() {
        let n = n as i64;
        return Some(if n > 1_000_000_000_000 { n } else { n * 1000 });
    }
    // RFC3339 string
    let raw = value.as_str()?;
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt: DateTime<FixedOffset>| dt.timestamp_millis())
}

pub fn extract_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.to_string(),
        Value::Array(items) => items
            .iter()
            .filter_map(extract_text_from_item)
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(map) => map
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        _ => String::new(),
    }
}

fn extract_text_from_item(item: &Value) -> Option<String> {
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");

    // tool_use: show tool name
    if item_type == "tool_use" {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        return Some(format!("[Tool: {name}]"));
    }

    // tool_result: extract nested content
    if item_type == "tool_result" {
        if let Some(content) = item.get("content") {
            let text = extract_text(content);
            if !text.is_empty() {
                return Some(text);
            }
        }
        return None;
    }

    if let Some(text) = item.get("text").and_then(|v| v.as_str()) {
        return Some(text.to_string());
    }

    if let Some(text) = item.get("input_text").and_then(|v| v.as_str()) {
        return Some(text.to_string());
    }

    if let Some(text) = item.get("output_text").and_then(|v| v.as_str()) {
        return Some(text.to_string());
    }

    if let Some(content) = item.get("content") {
        let text = extract_text(content);
        if !text.is_empty() {
            return Some(text);
        }
    }

    None
}

pub fn truncate_summary(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }

    let mut result = trimmed.chars().take(max_chars).collect::<String>();
    result.push_str("...");
    result
}

/// Maximum length of a session id that may be spliced into a resume command.
const MAX_SESSION_ID_LEN: usize = 128;

/// Whether a session id (read from a session file or database) is safe to
/// splice into a resume command line such as `claude --resume {id}`.
///
/// Accepts `^[A-Za-z0-9._:-]{1,128}$` (UUIDs, UUIDv7, `ses_…`, `session-…`)
/// and additionally rejects a leading `-`, so an id can never be parsed as a
/// CLI option. Anything else — shell metacharacters, whitespace, quotes,
/// non-ASCII — means the session gets no resume command.
pub fn is_safe_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_SESSION_ID_LEN
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

pub fn path_basename(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.trim_end_matches(['/', '\\']);
    let last = normalized
        .split(['/', '\\'])
        .next_back()
        .filter(|segment| !segment.is_empty())?;
    Some(last.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    #[test]
    fn parse_timestamp_to_ms_supports_integers_and_rfc3339() {
        assert_eq!(
            parse_timestamp_to_ms(&json!(1_771_061_953_033_i64)),
            Some(1_771_061_953_033)
        );
        assert_eq!(
            parse_timestamp_to_ms(&json!(1_771_061_953_i64)),
            Some(1_771_061_953_000)
        );
        assert_eq!(
            parse_timestamp_to_ms(&json!("1970-01-01T00:00:01Z")),
            Some(1_000)
        );
    }

    #[test]
    fn is_safe_session_id_accepts_known_formats_rejects_metachars() {
        for ok in [
            "4f8a2c1e-9b3d-4e5f-8a7b-1c2d3e4f5a6b", // UUIDv4
            "019f6af2-18b0-7673-958e-d25be650e172", // UUIDv7
            "ses_2b4c6d8e0f1a3b5c7d9e1f3a5b7c",     // OpenCode
            "session-to-delete",                    // test fixture style
            "rollout-2026-03-06T10:00:00.123_abc",  // dots, colons, underscores
            "a",
            &"x".repeat(128),
        ] {
            assert!(is_safe_session_id(ok), "should accept {ok:?}");
        }

        for bad in [
            "",
            "abc;touch pwned",
            "abc && rm -rf ~",
            "$(touch pwned)",
            "`id`",
            "$HOME",
            "abc def",
            "abc\ndef",
            "it's",
            "\"quoted\"",
            "a|b",
            "a>b",
            "a/b",
            "a\\b",
            "中文",
            "--dangerously-skip-permissions",
            "-x",
            &"x".repeat(129),
        ] {
            assert!(!is_safe_session_id(bad), "should reject {bad:?}");
        }
    }

    fn tail_of(bytes: &[u8], tail_n: usize) -> (Vec<String>, u64) {
        let mut cursor = Cursor::new(bytes.to_vec());
        read_tail_lines(&mut cursor, bytes.len() as u64, tail_n).expect("read tail")
    }

    fn jsonl_line(ts_minute: usize, text: &str) -> String {
        format!(
            "{{\"timestamp\":\"2026-03-06T10:{:02}:00Z\",\"text\":\"{text}\"}}\n",
            ts_minute % 60
        )
    }

    #[test]
    fn tail_survives_seek_inside_multibyte_char() {
        let body: String = (0..40)
            .map(|i| jsonl_line(i, &"中文".repeat(150)))
            .collect();
        let window = TAIL_WINDOW_BYTES as usize;

        // Pad the *last* line with ASCII so that the first byte of the 16 KiB
        // window is a UTF-8 continuation byte (positions are counted from the end).
        let mut found = None;
        for pad in 0..16 {
            let last = format!(
                "{{\"timestamp\":\"2026-03-06T11:00:00Z\",\"pad\":\"{}\",\"text\":\"结束\"}}\n",
                "x".repeat(pad)
            );
            let bytes = format!("{body}{last}").into_bytes();
            let first = bytes[bytes.len() - window];
            if (0x80..=0xBF).contains(&first) {
                found = Some((bytes, last));
                break;
            }
        }
        let (bytes, last) = found.expect("padding that lands the window on a continuation byte");
        // Guard: the scenario under test really is "window starts mid-character".
        assert!((0x80..=0xBF).contains(&bytes[bytes.len() - window]));
        assert!(std::str::from_utf8(&bytes[bytes.len() - window..]).is_err());

        let (tail, bytes_read) = tail_of(&bytes, 30);
        assert!(!tail.is_empty(), "tail must not be empty");
        assert_eq!(tail.last().map(String::as_str), Some(last.trim_end()));
        assert!(tail.iter().all(|line| !line.contains('\u{FFFD}')));
        assert_eq!(bytes_read, TAIL_WINDOW_BYTES);
    }

    #[test]
    fn tail_includes_last_line_longer_than_window() {
        let mut content = String::new();
        for i in 0..1000 {
            content.push_str(&jsonl_line(i, "short line"));
        }
        let long_last = format!(
            "{{\"timestamp\":\"2026-03-06T12:00:00Z\",\"text\":\"{}\"}}",
            "y".repeat(40 * 1024)
        );
        content.push_str(&long_last);
        content.push('\n');

        assert!(content.len() as u64 > 4 * TAIL_WINDOW_BYTES);

        let (tail, bytes_read) = tail_of(content.as_bytes(), 30);
        assert_eq!(tail.last(), Some(&long_last));
        // 16 KiB -> 32 KiB -> 64 KiB: the first window that holds a complete line.
        assert_eq!(bytes_read, 4 * TAIL_WINDOW_BYTES);
    }

    #[test]
    fn tail_returns_final_line_of_several_mib() {
        let long_last = "z".repeat(3 * 1024 * 1024);
        let content = format!("{}\n{long_last}\n", "first line");
        let (tail, bytes_read) = tail_of(content.as_bytes(), 30);
        assert_eq!(tail.last(), Some(&long_last));
        assert!(bytes_read <= MAX_TAIL_WINDOW_BYTES);
    }

    #[test]
    fn tail_window_is_capped_when_no_newline_found() {
        let content = format!("start\n{}", "q".repeat(5 * 1024 * 1024));
        let (tail, bytes_read) = tail_of(content.as_bytes(), 30);
        assert!(tail.is_empty());
        assert_eq!(bytes_read, MAX_TAIL_WINDOW_BYTES);
    }

    #[test]
    fn common_case_reads_single_window() {
        let content: String = (0..2000).map(|i| jsonl_line(i, "regular entry")).collect();
        assert!(content.len() as u64 > 4 * TAIL_WINDOW_BYTES);

        let (tail, bytes_read) = tail_of(content.as_bytes(), 30);
        assert_eq!(bytes_read, TAIL_WINDOW_BYTES);
        assert_eq!(tail.len(), 30);
        let expected: Vec<String> = content
            .lines()
            .skip(2000 - 30)
            .map(str::to_string)
            .collect();
        assert_eq!(tail, expected);
    }

    #[test]
    fn invalid_utf8_line_does_not_truncate_tail() {
        let mut bytes: Vec<u8> = Vec::new();
        for i in 0..1000 {
            bytes.extend_from_slice(jsonl_line(i, "before").as_bytes());
        }
        bytes.extend_from_slice(b"{\"broken\":\"\xff\xfe\"}\r\n");
        let after: Vec<String> = (0..5).map(|i| jsonl_line(i, "after")).collect();
        for line in &after {
            bytes.extend_from_slice(line.as_bytes());
        }

        let (tail, _) = tail_of(&bytes, 30);
        assert_eq!(tail.len(), 30);
        let n = tail.len();
        let expected_after: Vec<&str> = after.iter().map(|l| l.trim_end()).collect();
        assert_eq!(
            tail[n - 5..].iter().map(String::as_str).collect::<Vec<_>>(),
            expected_after
        );
        assert!(tail[n - 6].contains('\u{FFFD}'));
        assert!(!tail[n - 6].ends_with('\r'));
    }

    #[test]
    fn small_file_keeps_lines_after_invalid_utf8() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("small.jsonl");
        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend_from_slice(b"first\n");
        bytes.extend_from_slice(b"bad \xc3 byte\r\n");
        bytes.extend_from_slice(b"\n");
        bytes.extend_from_slice(b"third\n");
        bytes.extend_from_slice(b"fourth");
        std::fs::write(&path, &bytes).expect("write");

        let (head, tail) = read_head_tail_lines(&path, 10, 2).expect("read");
        assert_eq!(head.len(), 4, "empty lines are dropped: {head:?}");
        assert_eq!(head[0], "first");
        assert_eq!(head[1], "bad \u{FFFD} byte");
        assert_eq!(head[2], "third");
        assert_eq!(head[3], "fourth");
        assert_eq!(tail, vec!["third".to_string(), "fourth".to_string()]);
    }

    #[test]
    fn large_file_head_and_tail_are_lossy_and_complete() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("large.jsonl");
        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend_from_slice(b"head \xff one\r\n\nhead two\n");
        for i in 0..1000 {
            bytes.extend_from_slice(jsonl_line(i, "middle").as_bytes());
        }
        bytes.extend_from_slice(b"last line\n");
        std::fs::write(&path, &bytes).expect("write");

        let (head, tail) = read_head_tail_lines(&path, 2, 3).expect("read");
        assert_eq!(
            head,
            vec!["head \u{FFFD} one".to_string(), "head two".to_string()]
        );
        assert_eq!(tail.len(), 3);
        assert_eq!(tail[2], "last line");
    }
}
