use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use chrono::{DateTime, FixedOffset};
use serde_json::Value;

/// Maximum number of characters for session titles (shared across providers).
pub const TITLE_MAX_CHARS: usize = 80;

/// Initial size of the tail window read from the end of a file.
const TAIL_WINDOW_BYTES: u64 = 16_384;
/// The tail window doubles (up to this cap) until it holds a complete line.
const TAIL_WINDOW_MAX_BYTES: u64 = 1024 * 1024;

/// Decode one raw line (without its `\n`); `None` for invalid UTF-8 so that a
/// single bad line is skipped instead of ending the whole scan.
fn decode_line(raw: &[u8]) -> Option<String> {
    let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
    String::from_utf8(raw.to_vec()).ok()
}

/// Split bytes into lines like `BufRead::lines`, skipping invalid UTF-8 lines.
fn split_lines(bytes: &[u8]) -> Vec<String> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let body = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    body.split(|b| *b == b'\n')
        .filter_map(decode_line)
        .collect()
}

/// Read the first `head_n` lines and last `tail_n` lines from a file.
/// For small files (< 16 KB), reads all lines once to avoid unnecessary seeking.
///
/// Lines are decoded one by one: an invalid UTF-8 line (or the partial line at
/// the start of the tail window, which may begin mid-character) is skipped
/// without dropping the lines after it.
pub fn read_head_tail_lines(
    path: &Path,
    head_n: usize,
    tail_n: usize,
) -> io::Result<(Vec<String>, Vec<String>)> {
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();

    // For small files, read all lines once and split
    if file_len < TAIL_WINDOW_BYTES {
        let mut bytes = Vec::with_capacity(file_len as usize);
        file.read_to_end(&mut bytes)?;
        let all = split_lines(&bytes);
        let head = all.iter().take(head_n).cloned().collect();
        let skip = all.len().saturating_sub(tail_n);
        let tail = all.into_iter().skip(skip).collect();
        return Ok((head, tail));
    }

    // Read head lines from the beginning
    let mut reader = BufReader::new(file);
    let mut head = Vec::with_capacity(head_n);
    let mut raw = Vec::new();
    while head.len() < head_n {
        raw.clear();
        if reader.read_until(b'\n', &mut raw)? == 0 {
            break;
        }
        let line = raw.strip_suffix(b"\n").unwrap_or(&raw);
        if let Some(line) = decode_line(line) {
            head.push(line);
        }
    }

    let tail = read_tail_lines(path, file_len, tail_n)?;
    Ok((head, tail))
}

/// Read the last `tail_n` complete lines, growing the window from 16 KB up to
/// 1 MB while it does not yet contain a complete line (e.g. a huge last line).
fn read_tail_lines(path: &Path, file_len: u64, tail_n: usize) -> io::Result<Vec<String>> {
    let mut file = File::open(path)?;
    let mut window = TAIL_WINDOW_BYTES;
    loop {
        // Start one byte early: if that byte is '\n', the window begins on a line start.
        let start = file_len.saturating_sub(window.saturating_add(1));
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::with_capacity((file_len - start) as usize);
        (&mut file).take(file_len - start).read_to_end(&mut bytes)?;

        let complete = if start > 0 {
            // Drop the partial first line (up to and including its newline).
            bytes
                .iter()
                .position(|b| *b == b'\n')
                .map(|newline| &bytes[newline + 1..])
        } else {
            Some(&bytes[..])
        };

        match complete {
            Some(chunk) if !chunk.is_empty() || start == 0 => {
                let lines = split_lines(chunk);
                let skip = lines.len().saturating_sub(tail_n);
                return Ok(lines.into_iter().skip(skip).collect());
            }
            _ if start > 0 && window < TAIL_WINDOW_MAX_BYTES => {
                window = (window * 2).min(TAIL_WINDOW_MAX_BYTES);
            }
            _ => return Ok(Vec::new()),
        }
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

    fn jsonl_line(i: usize, text: &str) -> String {
        format!("{{\"i\":{i},\"text\":\"{text}\"}}\n")
    }

    #[test]
    fn tail_survives_window_starting_inside_a_multibyte_char() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.jsonl");
        let mut content = String::new();
        let mut i = 0;
        while content.len() < 40_000 {
            content.push_str(&jsonl_line(i, "你好世界，这是一段很长的中文对话内容"));
            i += 1;
        }
        // Pad the last line (JSON whitespace before its newline) one byte at a
        // time until len - 16384 lands on a UTF-8 continuation byte.
        let mut bytes = content;
        for _ in 0..256 {
            let pos = bytes.len() - 16_384;
            if (bytes.as_bytes()[pos] & 0b1100_0000) == 0b1000_0000 {
                break;
            }
            bytes.insert(bytes.len() - 1, ' ');
        }
        let pos = bytes.len() - 16_384;
        assert_eq!(bytes.as_bytes()[pos] & 0b1100_0000, 0b1000_0000);
        std::fs::write(&path, &bytes).unwrap();

        let (head, tail) = read_head_tail_lines(&path, 2, 3).unwrap();
        assert_eq!(head.len(), 2);
        let expected: Vec<String> = bytes
            .lines()
            .rev()
            .take(3)
            .map(str::to_string)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        assert_eq!(tail, expected);
    }

    #[test]
    fn tail_window_grows_for_a_very_long_last_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.jsonl");
        let big = "x".repeat(40_000);
        let content = format!(
            "{}{}{}",
            jsonl_line(0, "first"),
            jsonl_line(1, "second"),
            jsonl_line(2, &big)
        );
        std::fs::write(&path, &content).unwrap();

        let (_, tail) = read_head_tail_lines(&path, 1, 2).unwrap();
        assert_eq!(tail.len(), 2);
        assert!(tail[1].contains(&big));
        assert!(tail[0].contains("second"));
    }

    #[test]
    fn invalid_utf8_lines_are_skipped_without_dropping_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.jsonl");

        // Small file path.
        let mut small = Vec::new();
        small.extend_from_slice(jsonl_line(0, "a").as_bytes());
        small.extend_from_slice(b"\xff\xfe broken\n");
        small.extend_from_slice(jsonl_line(1, "b").as_bytes());
        std::fs::write(&path, &small).unwrap();
        let (head, tail) = read_head_tail_lines(&path, 5, 5).unwrap();
        assert_eq!(head.len(), 2);
        assert_eq!(tail.len(), 2);

        // Large file: bad line in both head and tail.
        let mut large = Vec::new();
        large.extend_from_slice(b"\xff bad head\n");
        for i in 0..2_000 {
            large.extend_from_slice(jsonl_line(i, "line").as_bytes());
        }
        large.extend_from_slice(b"\xc3 bad tail\n");
        large.extend_from_slice(jsonl_line(9_999, "last").as_bytes());
        std::fs::write(&path, &large).unwrap();
        let (head, tail) = read_head_tail_lines(&path, 2, 3).unwrap();
        assert_eq!(head.len(), 2);
        assert!(head[0].contains("\"i\":0"));
        assert_eq!(tail.len(), 3);
        assert!(tail[2].contains("last"));
        assert!(tail[1].contains("\"i\":1999"));
    }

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
}
