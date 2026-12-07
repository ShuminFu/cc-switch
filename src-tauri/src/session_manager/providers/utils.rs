use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset};
use serde_json::Value;

/// Maximum number of characters for session titles (shared across providers).
pub const TITLE_MAX_CHARS: usize = 80;

/// Size of the tail window read from the end of large session files.
const TAIL_WINDOW_BYTES: u64 = 16 * 1024;

/// Upper bound for the tail window when the final line alone exceeds it.
const MAX_TAIL_WINDOW_BYTES: u64 = 4 * 1024 * 1024;

/// Maximum directory depth (below the scan root) that session walkers descend into.
pub(crate) const SESSION_WALK_MAX_DEPTH: usize = 16;

/// Recursively collect files under `root` for which `keep` returns true.
///
/// Directory symlinks are followed, but every directory (identified by its
/// canonical path) is visited at most once, so symlink loops terminate and a
/// directory reachable through several links is listed once. Directories more
/// than `max_depth` levels below `root` are not read. Unreadable entries are
/// skipped, and a missing root yields no files. The result is sorted by path so
/// callers get a stable order.
pub(crate) fn collect_files(
    root: &Path,
    max_depth: usize,
    keep: impl Fn(&Path) -> bool,
) -> Vec<PathBuf> {
    let canonical_root = match fs::canonicalize(root) {
        Ok(canonical) => canonical,
        // Some Windows volumes (RAM disks, virtual or FUSE-style drives) cannot be
        // canonicalized even though they can be read. Walk them anyway, keyed by the
        // root as given; the depth bound still guarantees termination.
        Err(_) if root.is_dir() => root.to_path_buf(),
        Err(_) => return Vec::new(),
    };

    let mut files = Vec::new();
    let mut visited = HashSet::from([canonical_root.clone()]);
    // (path as reached from `root`, canonical path, depth below `root`)
    let mut stack = vec![(root.to_path_buf(), canonical_root, 0usize)];

    while let Some((dir, canonical_dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();

            let canonical = if file_type.is_symlink() {
                let Ok(target) = fs::metadata(&path) else {
                    continue;
                };
                if target.is_file() {
                    if keep(&path) {
                        files.push(path);
                    }
                    continue;
                }
                if !target.is_dir() || depth >= max_depth {
                    continue;
                }
                let Ok(canonical) = fs::canonicalize(&path) else {
                    continue;
                };
                canonical
            } else if file_type.is_dir() {
                canonical_dir.join(entry.file_name())
            } else {
                if file_type.is_file() && keep(&path) {
                    files.push(path);
                }
                continue;
            };

            if depth < max_depth && visited.insert(canonical.clone()) {
                stack.push((path, canonical, depth + 1));
            }
        }
    }

    files.sort();
    files
}

/// Whether `path` has exactly the extension `ext` (case-sensitive, without the dot).
pub(crate) fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some(ext)
}

/// Read the first `head_n` lines and last `tail_n` lines from a file.
///
/// Lines are split on `\n` (a trailing `\r` is stripped) and decoded lossily,
/// so a window that starts mid-character or a line with invalid UTF-8 never
/// hides the lines around it. Empty lines are returned like `BufRead::lines`.
///
/// For small files (< 16 KiB), reads the whole file once. Otherwise the tail
/// comes from the last 16 KiB; that window only grows (doubling, up to 4 MiB)
/// when it contains no complete line, e.g. when the final line is huge.
pub fn read_head_tail_lines(
    path: &Path,
    head_n: usize,
    tail_n: usize,
) -> io::Result<(Vec<String>, Vec<String>)> {
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();

    if file_len < TAIL_WINDOW_BYTES {
        let mut bytes = Vec::with_capacity(file_len as usize);
        file.read_to_end(&mut bytes)?;
        let all = split_lines(&bytes);
        let head = all
            .iter()
            .take(head_n)
            .map(|line| decode_line(line))
            .collect();
        let tail = last_lines(&all, tail_n);
        return Ok((head, tail));
    }

    let mut reader = BufReader::new(file);
    let mut head = Vec::with_capacity(head_n);
    let mut buf = Vec::new();
    while head.len() < head_n {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        if buf.last() == Some(&b'\n') {
            buf.pop();
        }
        head.push(decode_line(&buf));
    }

    let mut file = reader.into_inner();
    let mut window = TAIL_WINDOW_BYTES;
    let tail = loop {
        let start = file_len.saturating_sub(window);
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::with_capacity((file_len - start) as usize);
        (&mut file).take(file_len - start).read_to_end(&mut bytes)?;

        let mut lines = split_lines(&bytes);
        // The first segment is (usually) the remainder of a line cut by the seek.
        if start > 0 && !lines.is_empty() {
            lines.remove(0);
        }
        if !lines.is_empty() || start == 0 || window >= MAX_TAIL_WINDOW_BYTES {
            break last_lines(&lines, tail_n);
        }
        window *= 2;
    };

    Ok((head, tail))
}

/// Split raw bytes into lines on `\n`, like `BufRead::lines` but without
/// decoding: a trailing newline does not produce an extra empty line.
fn split_lines(bytes: &[u8]) -> Vec<&[u8]> {
    let mut lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    if lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines
}

fn last_lines(lines: &[&[u8]], n: usize) -> Vec<String> {
    let skip = lines.len().saturating_sub(n);
    lines[skip..].iter().map(|line| decode_line(line)).collect()
}

/// Decode one line (without its `\n`) lossily, stripping a trailing `\r`.
fn decode_line(line: &[u8]) -> String {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    String::from_utf8_lossy(line).into_owned()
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
    use std::ffi::OsStr;
    use std::io::Write;
    use tempfile::{tempdir, NamedTempFile};

    fn write_temp(bytes: &[u8]) -> NamedTempFile {
        let mut file = NamedTempFile::new().expect("create temp file");
        file.write_all(bytes).expect("write temp file");
        file.flush().expect("flush temp file");
        file
    }

    fn cjk_line(index: usize) -> String {
        format!(
            "{{\"index\":{index},\"text\":\"{}\"}}",
            "中".repeat(100 + index % 7)
        )
    }

    #[test]
    fn tail_survives_seek_into_multibyte_char() {
        // Pad the last line until the 16 KiB tail window starts on a UTF-8
        // continuation byte, which used to make `lines()` give up on the tail.
        let (bytes, last_line) = (0..64)
            .find_map(|pad| {
                let mut lines: Vec<String> = (0..200).map(cjk_line).collect();
                let last = format!("{{\"last\":true,\"pad\":\"{}\"}}", "x".repeat(pad));
                lines.push(last.clone());
                let bytes = format!("{}\n", lines.join("\n")).into_bytes();
                let pos = bytes.len() - TAIL_WINDOW_BYTES as usize;
                ((bytes[pos] & 0xC0) == 0x80).then_some((bytes, last))
            })
            .expect("some padding puts the window start inside a character");
        assert!(bytes.len() > TAIL_WINDOW_BYTES as usize);
        assert_eq!(bytes[bytes.len() - TAIL_WINDOW_BYTES as usize] & 0xC0, 0x80);

        let file = write_temp(&bytes);
        let (head, tail) = read_head_tail_lines(file.path(), 10, 30).expect("read");

        assert_eq!(head.len(), 10);
        assert_eq!(head[0], cjk_line(0));
        assert_eq!(tail.len(), 30);
        assert_eq!(tail.last(), Some(&last_line));
        assert_eq!(tail[tail.len() - 2], cjk_line(199));
        assert!(tail.iter().all(|line| !line.contains('\u{FFFD}')));
    }

    #[test]
    fn tail_includes_oversized_last_line() {
        let mut content = String::new();
        for i in 0..50 {
            content.push_str(&format!("{{\"index\":{i}}}\n"));
        }
        let big_line = format!("{{\"big\":\"{}\"}}", "a".repeat(100_000));
        content.push_str(&big_line);
        content.push('\n');

        let file = write_temp(content.as_bytes());
        let (_, tail) = read_head_tail_lines(file.path(), 10, 30).expect("read");

        assert_eq!(tail.last(), Some(&big_line));
        // The grown window (128 KiB) holds the whole small-line prefix too.
        assert_eq!(tail.len(), 30);
        assert_eq!(tail[0], "{\"index\":21}");
    }

    #[test]
    fn tail_does_not_grow_for_normal_lines() {
        let lines: Vec<String> = (0..40)
            .map(|i| format!("{i:02}:{}", "b".repeat(2048 - 3)))
            .collect();
        let content = format!("{}\n", lines.join("\n"));

        let file = write_temp(content.as_bytes());
        let (head, tail) = read_head_tail_lines(file.path(), 10, 30).expect("read");

        assert_eq!(head, lines[..10].to_vec());
        // Only the complete lines inside a single 16 KiB window are returned.
        assert!(tail.len() < 30, "window grew: got {} lines", tail.len());
        assert_eq!(tail.len(), 7);
        assert_eq!(tail.as_slice(), &lines[33..]);
    }

    #[test]
    fn invalid_utf8_line_does_not_truncate_small_file() {
        let mut bytes = b"first\n".to_vec();
        bytes.extend_from_slice(b"\xff\xfe\n");
        bytes.extend_from_slice(b"after\nlast\n");

        let file = write_temp(&bytes);
        let (head, tail) = read_head_tail_lines(file.path(), 10, 10).expect("read");

        let expected = vec![
            "first".to_string(),
            "\u{FFFD}\u{FFFD}".to_string(),
            "after".to_string(),
            "last".to_string(),
        ];
        assert_eq!(head, expected);
        assert_eq!(tail, expected);
    }

    #[test]
    fn invalid_utf8_line_does_not_truncate_large_file() {
        let mut bytes = Vec::new();
        for i in 0..400 {
            bytes.extend_from_slice(format!("line-{i:04}\n").as_bytes());
            if i == 4 || i == 395 {
                bytes.extend_from_slice(b"\xff\xfe\n");
            }
            if i == 200 {
                // Pad past the small-file threshold without disturbing the edges.
                bytes.extend_from_slice(&[b'p'; TAIL_WINDOW_BYTES as usize]);
                bytes.push(b'\n');
            }
        }
        assert!(bytes.len() > TAIL_WINDOW_BYTES as usize);

        let file = write_temp(&bytes);
        let (head, tail) = read_head_tail_lines(file.path(), 10, 10).expect("read");

        assert_eq!(head.len(), 10);
        assert_eq!(head[5], "\u{FFFD}\u{FFFD}");
        assert_eq!(head[6], "line-0005");
        assert_eq!(head[9], "line-0008");
        assert_eq!(tail.len(), 10);
        assert_eq!(tail[5], "\u{FFFD}\u{FFFD}");
        assert_eq!(tail[6], "line-0396");
        assert_eq!(tail[9], "line-0399");
    }

    #[test]
    fn small_file_head_and_tail_keep_empty_lines() {
        let file = write_temp(b"a\n\nb\r\n\nc");
        let (head, tail) = read_head_tail_lines(file.path(), 3, 3).expect("read");

        assert_eq!(head, vec!["a", "", "b"]);
        assert_eq!(tail, vec!["b", "", "c"]);

        let empty = write_temp(b"");
        let (head, tail) = read_head_tail_lines(empty.path(), 3, 3).expect("read");
        assert!(head.is_empty());
        assert!(tail.is_empty());
    }

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
        fs::write(path, "{}").expect("write file");
    }

    fn relative(root: &Path, files: &[PathBuf]) -> Vec<String> {
        files
            .iter()
            .map(|p| {
                p.strip_prefix(root)
                    .expect("path under root")
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    #[test]
    fn collect_files_nested_matching_ext() {
        let temp = tempdir().expect("tempdir");
        let root = temp.path();
        touch(&root.join("top.jsonl"));
        touch(&root.join("a/one.jsonl"));
        touch(&root.join("a/b/c/two.jsonl"));
        touch(&root.join("a/notes.txt"));
        touch(&root.join("a/b/three.json"));
        fs::create_dir_all(root.join("dir.jsonl")).expect("dir named like a file");

        let files = collect_files(root, SESSION_WALK_MAX_DEPTH, |p| has_extension(p, "jsonl"));

        assert_eq!(
            relative(root, &files),
            vec!["a/b/c/two.jsonl", "a/one.jsonl", "top.jsonl"]
        );
    }

    #[test]
    fn collect_files_missing_root_is_empty() {
        let temp = tempdir().expect("tempdir");
        let files = collect_files(&temp.path().join("missing"), SESSION_WALK_MAX_DEPTH, |_| {
            true
        });
        assert!(files.is_empty());
    }

    #[test]
    fn collect_files_respects_max_depth() {
        let temp = tempdir().expect("tempdir");
        let root = temp.path();
        touch(&root.join("d0.json"));
        touch(&root.join("a/d1.json"));
        touch(&root.join("a/b/d2.json"));
        touch(&root.join("a/b/c/d3.json"));

        let files = collect_files(root, 0, |p| has_extension(p, "json"));
        assert_eq!(relative(root, &files), vec!["d0.json"]);

        let files = collect_files(root, 2, |p| has_extension(p, "json"));
        assert_eq!(
            relative(root, &files),
            vec!["a/b/d2.json", "a/d1.json", "d0.json"]
        );
    }

    #[test]
    fn collect_files_by_file_name_predicate() {
        let temp = tempdir().expect("tempdir");
        let root = temp.path();
        touch(&root.join("s1/summary.json"));
        touch(&root.join("s1/chat_history.jsonl"));
        touch(&root.join("nested/s2/summary.json"));
        touch(&root.join("nested/s2/other.json"));

        let files = collect_files(root, SESSION_WALK_MAX_DEPTH, |p| {
            p.file_name() == Some(OsStr::new("summary.json"))
        });

        assert_eq!(
            relative(root, &files),
            vec!["nested/s2/summary.json", "s1/summary.json"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn collect_files_symlink_loop_terminates_without_duplicates() {
        use std::os::unix::fs::symlink;

        let temp = tempdir().expect("tempdir");
        let root = temp.path();
        touch(&root.join("top.jsonl"));
        touch(&root.join("a/inner.jsonl"));
        symlink(root, root.join("a/loop")).expect("symlink to root");
        symlink(root.join("a"), root.join("a/self")).expect("symlink to parent");

        let files = collect_files(root, SESSION_WALK_MAX_DEPTH, |p| has_extension(p, "jsonl"));

        assert_eq!(relative(root, &files), vec!["a/inner.jsonl", "top.jsonl"]);
    }

    #[cfg(unix)]
    #[test]
    fn collect_files_symlinked_dir_followed_once() {
        use std::os::unix::fs::symlink;

        let temp = tempdir().expect("tempdir");
        let root = temp.path().join("root");
        let external = temp.path().join("external");
        touch(&external.join("shared.jsonl"));
        touch(&temp.path().join("loose.jsonl"));
        fs::create_dir_all(&root).expect("root");
        symlink(&external, root.join("link-a")).expect("first link");
        symlink(&external, root.join("link-b")).expect("second link");
        symlink(
            temp.path().join("loose.jsonl"),
            root.join("file-link.jsonl"),
        )
        .expect("file link");
        symlink(temp.path().join("gone"), root.join("dangling.jsonl")).expect("dangling link");

        let files = collect_files(&root, SESSION_WALK_MAX_DEPTH, |p| has_extension(p, "jsonl"));
        let names = relative(&root, &files);

        assert_eq!(names.len(), 2, "unexpected files: {names:?}");
        assert!(names.contains(&"file-link.jsonl".to_string()));
        assert!(
            names == ["file-link.jsonl", "link-a/shared.jsonl"]
                || names == ["file-link.jsonl", "link-b/shared.jsonl"],
            "unexpected files: {names:?}"
        );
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
