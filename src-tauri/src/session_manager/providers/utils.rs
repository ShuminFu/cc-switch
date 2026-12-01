use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::path::Path;

use chrono::{DateTime, FixedOffset};
use serde_json::Value;

/// Maximum number of characters for session titles (shared across providers).
pub const TITLE_MAX_CHARS: usize = 80;

/// Upper bound for the adaptive tail window (avoid reading huge transcripts).
const MAX_TAIL_WINDOW: u64 = 4 * 1024 * 1024;

/// Last-modified time of a file in milliseconds, used when a session file has no
/// parseable timestamp in its tail.
pub fn file_mtime_ms(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let dur = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(dur.as_millis() as i64)
}

/// Per-file parse cache keyed by (mtime, size) (SESS-02).
///
/// Session lists are re-scanned on every refresh / window focus; re-parsing
/// thousands of unchanged JSONL files dominates that cost. Entries are keyed by
/// path and invalidated whenever the file's mtime or size changes.
type ParseCacheEntry = (
    std::time::SystemTime,
    u64,
    Option<crate::session_manager::SessionMeta>,
    // The parser reported the file as corrupt (SESS-07).
    bool,
);

thread_local! {
    /// Files skipped as corrupt on this thread since [`take_skipped_files`]
    /// (SESS-07). Each provider scanner runs on its own thread.
    static SKIPPED_FILES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Record that a session file could not be read or parsed at all (SESS-07).
///
/// Parsers call this only for files that look like a session file but are
/// unreadable or not valid JSON / JSONL; a well-formed file that simply is not
/// a session (sub-agent transcript, missing id, …) is not counted.
pub fn mark_corrupt(path: &Path) {
    log::debug!("[Sessions] 跳过损坏的会话文件: {}", path.display());
    SKIPPED_FILES.with(|c| c.set(c.get().saturating_add(1)));
}

/// Number of corrupt files recorded on this thread; resets the counter.
pub fn take_skipped_files() -> u32 {
    SKIPPED_FILES.with(|c| c.replace(0))
}

fn skipped_files_now() -> u32 {
    SKIPPED_FILES.with(|c| c.get())
}

/// JSONL head/tail lines where no non-empty line is valid JSON: the file is
/// corrupt rather than a non-session file.
pub fn jsonl_lines_unparseable(head: &[String], tail: &[String]) -> bool {
    let mut any = false;
    for line in head.iter().chain(tail) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        any = true;
        if serde_json::from_str::<serde::de::IgnoredAny>(line).is_ok() {
            return false;
        }
    }
    any
}

fn parse_cache(
) -> &'static std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, ParseCacheEntry>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, ParseCacheEntry>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Parse `path` with `parse`, reusing the previous result while the file is unchanged.
pub fn cached_session_parse(
    path: &Path,
    parse: impl FnOnce(&Path) -> Option<crate::session_manager::SessionMeta>,
) -> Option<crate::session_manager::SessionMeta> {
    let Ok(meta) = std::fs::metadata(path) else {
        return parse(path);
    };
    let (Ok(mtime), size) = (meta.modified(), meta.len()) else {
        return parse(path);
    };
    if let Ok(cache) = parse_cache().lock() {
        if let Some((m, s, value, corrupt)) = cache.get(path) {
            if *m == mtime && *s == size {
                if *corrupt {
                    mark_corrupt(path);
                }
                return value.clone();
            }
        }
    }
    let before = skipped_files_now();
    let value = parse(path);
    let corrupt = skipped_files_now() > before;
    if let Ok(mut cache) = parse_cache().lock() {
        cache.insert(path.to_path_buf(), (mtime, size, value.clone(), corrupt));
    }
    value
}

/// Drop cache entries for files that no longer exist under the scanned set.
pub fn retain_cached_sessions(live: &std::collections::HashSet<std::path::PathBuf>, root: &Path) {
    if let Ok(mut cache) = parse_cache().lock() {
        cache.retain(|p, _| !p.starts_with(root) || live.contains(p));
    }
}

/// Maximum directory depth walked when collecting session files.
const MAX_WALK_DEPTH: usize = 16;

/// Recursively collect files under `root` that match `predicate`.
///
/// Symlinked directories are followed (users commonly symlink session folders),
/// but every directory is visited at most once (by canonical path) and the walk
/// stops at [`MAX_WALK_DEPTH`], so a symlink loop cannot recurse forever (SESS-06).
pub fn collect_files_recursive(
    root: &Path,
    files: &mut Vec<std::path::PathBuf>,
    predicate: &dyn Fn(&Path) -> bool,
) {
    let mut visited = std::collections::HashSet::new();
    walk(root, files, predicate, &mut visited, 0);

    fn walk(
        dir: &Path,
        files: &mut Vec<std::path::PathBuf>,
        predicate: &dyn Fn(&Path) -> bool,
        visited: &mut std::collections::HashSet<std::path::PathBuf>,
        depth: usize,
    ) {
        if depth > MAX_WALK_DEPTH {
            return;
        }
        let Ok(canonical) = dir.canonicalize() else {
            return;
        };
        if !visited.insert(canonical) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, files, predicate, visited, depth + 1);
            } else if predicate(&path) {
                files.push(path);
            }
        }
    }
}

/// Read the first `head_n` lines and last `tail_n` lines from a file.
/// For small files (< 16 KB), reads all lines once to avoid unnecessary seeking.
pub fn read_head_tail_lines(
    path: &Path,
    head_n: usize,
    tail_n: usize,
) -> io::Result<(Vec<String>, Vec<String>)> {
    let file = File::open(path)?;
    let file_len = file.metadata()?.len();

    // For small files, read all lines once and split
    if file_len < 16_384 {
        let reader = BufReader::new(file);
        let all: Vec<String> = reader.lines().map_while(Result::ok).collect();
        let head = all.iter().take(head_n).cloned().collect();
        let skip = all.len().saturating_sub(tail_n);
        let tail = all.into_iter().skip(skip).collect();
        return Ok((head, tail));
    }

    // Read head lines from the beginning
    let reader = BufReader::new(file);
    let head: Vec<String> = reader.lines().take(head_n).map_while(Result::ok).collect();

    // Read the tail with an adaptive window: tool results often produce a final
    // JSONL record larger than 16 KB, which would leave no complete line in a
    // fixed window (SESS-01). Grow the window until it contains `tail_n`
    // complete lines or covers the whole file.
    let mut window: u64 = 16_384;
    let tail = loop {
        let seek_pos = file_len.saturating_sub(window);
        let mut file2 = File::open(path)?;
        file2.seek(SeekFrom::Start(seek_pos))?;
        let tail_reader = BufReader::new(file2);
        let all_tail: Vec<String> = tail_reader.lines().map_while(Result::ok).collect();

        // Skip first partial line if we seeked into the middle of a line
        let skip_first = if seek_pos > 0 { 1 } else { 0 };
        let usable: Vec<String> = all_tail.into_iter().skip(skip_first).collect();
        let enough = usable.iter().filter(|l| !l.trim().is_empty()).count() >= tail_n.max(1);
        if enough || seek_pos == 0 || window >= MAX_TAIL_WINDOW {
            let skip = usable.len().saturating_sub(tail_n);
            break usable.into_iter().skip(skip).collect();
        }
        window = (window * 8).min(MAX_TAIL_WINDOW);
    };

    Ok((head, tail))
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

#[cfg(test)]
mod tail_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn walker_terminates_on_symlink_loop() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::write(a.join("s.jsonl"), "{}\n").unwrap();
        std::os::unix::fs::symlink(dir.path(), a.join("loop")).unwrap();
        let mut files = Vec::new();
        collect_files_recursive(dir.path(), &mut files, &|p| {
            p.extension().and_then(|e| e.to_str()) == Some("jsonl")
        });
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn corrupt_files_are_counted_even_from_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("bad.jsonl");
        std::fs::write(&p, "not json\n{also not\n").unwrap();
        take_skipped_files();
        let parse = |path: &Path| {
            let (head, tail) = read_head_tail_lines(path, 10, 30).ok()?;
            if jsonl_lines_unparseable(&head, &tail) {
                mark_corrupt(path);
            }
            None
        };
        cached_session_parse(&p, parse);
        assert_eq!(take_skipped_files(), 1);
        // Second scan hits the cache but still reports the skip.
        cached_session_parse(&p, parse);
        assert_eq!(take_skipped_files(), 1);
        assert!(!jsonl_lines_unparseable(
            &["{\"type\":\"x\"}".to_string()],
            &[]
        ));
        assert!(!jsonl_lines_unparseable(&[String::new()], &[]));
    }

    #[test]
    fn cached_parse_reuses_result_until_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        std::fs::write(&p, "a").unwrap();
        let calls = std::cell::Cell::new(0);
        let parse = |_: &Path| {
            calls.set(calls.get() + 1);
            None
        };
        cached_session_parse(&p, parse);
        cached_session_parse(&p, parse);
        assert_eq!(calls.get(), 1, "unchanged file must not be re-parsed");
        std::fs::write(&p, "ab").unwrap();
        cached_session_parse(&p, parse);
        assert_eq!(calls.get(), 2, "changed size must invalidate");
    }

    #[test]
    fn tail_survives_final_line_larger_than_16kb() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        let big = "x".repeat(200 * 1024);
        let content = format!(
            "{{\"first\":1}}\n{{\"mid\":2}}\n{{\"timestamp\":\"2026-01-01T00:00:00Z\",\"big\":\"{big}\"}}\n"
        );
        std::fs::write(&p, content).unwrap();
        let (_head, tail) = read_head_tail_lines(&p, 1, 1).unwrap();
        assert_eq!(tail.len(), 1);
        assert!(tail[0].contains("2026-01-01T00:00:00Z"));
        assert!(file_mtime_ms(&p).is_some());
    }
}
