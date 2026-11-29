use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset};
use serde_json::Value;

/// Maximum number of characters for session titles (shared across providers).
pub const TITLE_MAX_CHARS: usize = 80;

/// Default maximum directory depth for session scans. Session stores nest at most
/// a handful of levels (e.g. `sessions/YYYY/MM/DD/*.jsonl`); anything deeper is
/// either a symlink loop or unrelated data.
pub const MAX_SCAN_DEPTH: usize = 8;

/// Collect regular files below `root` that satisfy `matches`, without following
/// directory symlinks and without descending deeper than `max_depth` levels.
///
/// Symlinked *files* are still returned (some users symlink individual
/// transcripts), but symlinked directories are never traversed, so a symlink
/// loop cannot cause unbounded recursion. Results are sorted for determinism.
pub fn collect_files_bounded<F>(root: &Path, max_depth: usize, mut matches: F) -> Vec<PathBuf>
where
    F: FnMut(&Path) -> bool,
{
    let mut files = Vec::new();
    if !root.is_dir() {
        return files;
    }

    let walker = walkdir::WalkDir::new(root)
        .follow_links(false)
        .max_depth(max_depth)
        .sort_by_file_name();

    for entry in walker.into_iter().filter_map(Result::ok) {
        let file_type = entry.file_type();
        let is_file = if file_type.is_file() {
            true
        } else if file_type.is_symlink() {
            // Only accept symlinks that resolve to regular files.
            std::fs::metadata(entry.path())
                .map(|m| m.is_file())
                .unwrap_or(false)
        } else {
            false
        };
        if is_file && matches(entry.path()) {
            files.push(entry.into_path());
        }
    }

    files
}

/// Directory-listing cache (CCS-305): the file list of a tree is reused while
/// none of its directories changed (a directory's mtime changes whenever an
/// entry is added, removed or renamed in it). Validating costs one `stat`
/// per directory instead of a full `read_dir` walk.
#[derive(Clone)]
struct CachedListing {
    dirs: Vec<(PathBuf, Option<std::time::SystemTime>)>,
    files: Vec<PathBuf>,
}

/// (root, max depth, filter key)
type ListingKey = (PathBuf, usize, String);

static LISTING_CACHE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<ListingKey, CachedListing>>,
> = std::sync::LazyLock::new(Default::default);

fn dir_mtime(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::symlink_metadata(path).ok()?.modified().ok()
}

/// Like [`collect_files_bounded`], but reuses the previous listing of `root`
/// while no directory below it changed. `cache_key` identifies the filter.
pub fn collect_files_cached<F>(
    root: &Path,
    max_depth: usize,
    cache_key: &str,
    mut matches: F,
) -> Vec<PathBuf>
where
    F: FnMut(&Path) -> bool,
{
    let key = (root.to_path_buf(), max_depth, cache_key.to_string());
    if let Some(cached) = LISTING_CACHE.lock().ok().and_then(|c| c.get(&key).cloned()) {
        if cached
            .dirs
            .iter()
            .all(|(dir, mtime)| dir_mtime(dir) == *mtime)
        {
            return cached.files;
        }
    }

    let mut dirs = Vec::new();
    let mut files = Vec::new();
    if root.is_dir() {
        let walker = walkdir::WalkDir::new(root)
            .follow_links(false)
            .max_depth(max_depth)
            .sort_by_file_name();
        for entry in walker.into_iter().filter_map(Result::ok) {
            let file_type = entry.file_type();
            if file_type.is_dir() {
                dirs.push((entry.path().to_path_buf(), dir_mtime(entry.path())));
                continue;
            }
            let is_file = file_type.is_file()
                || (file_type.is_symlink()
                    && std::fs::metadata(entry.path())
                        .map(|m| m.is_file())
                        .unwrap_or(false));
            if is_file && matches(entry.path()) {
                files.push(entry.into_path());
            }
        }
    } else {
        // Remember that the root is missing so its creation invalidates.
        dirs.push((root.to_path_buf(), None));
    }
    if let Ok(mut cache) = LISTING_CACHE.lock() {
        cache.insert(
            key,
            CachedListing {
                dirs,
                files: files.clone(),
            },
        );
    }
    files
}

/// Convenience wrapper: collect files with the given extension (no leading dot).
pub fn collect_files_with_extension(
    root: &Path,
    extension: &str,
    max_depth: usize,
) -> Vec<PathBuf> {
    collect_files_bounded(root, max_depth, |path| {
        path.extension().and_then(|ext| ext.to_str()) == Some(extension)
    })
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

    // Seek to last ~16 KB for tail lines
    let seek_pos = file_len.saturating_sub(16_384);
    let mut file2 = File::open(path)?;
    file2.seek(SeekFrom::Start(seek_pos))?;
    let tail_reader = BufReader::new(file2);
    let all_tail: Vec<String> = tail_reader.lines().map_while(Result::ok).collect();

    // Skip first partial line if we seeked into the middle of a line
    let skip_first = if seek_pos > 0 { 1 } else { 0 };
    let usable: Vec<String> = all_tail.into_iter().skip(skip_first).collect();
    let skip = usable.len().saturating_sub(tail_n);
    let tail = usable.into_iter().skip(skip).collect();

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

    #[cfg(unix)]
    #[test]
    fn collect_files_bounded_survives_symlink_loops() {
        let dir = tempfile::tempdir().expect("tempdir");
        let nested = dir.path().join("a").join("b");
        std::fs::create_dir_all(&nested).expect("mkdir");
        std::fs::write(nested.join("s.jsonl"), "{}\n").expect("write");
        // loop: a/b/loop -> a
        std::os::unix::fs::symlink(dir.path().join("a"), nested.join("loop")).expect("symlink");
        // self loop at root
        std::os::unix::fs::symlink(dir.path(), dir.path().join("self")).expect("symlink");

        let files = collect_files_with_extension(dir.path(), "jsonl", MAX_SCAN_DEPTH);
        assert_eq!(files, vec![nested.join("s.jsonl")]);
    }

    #[test]
    fn listing_cache_reuses_unchanged_trees_and_sees_changes() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("p1");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("a.jsonl"), "{}").unwrap();
        let list = |dir: &Path| {
            collect_files_cached(dir, MAX_SCAN_DEPTH, "jsonl-test", |p| {
                p.extension().and_then(|e| e.to_str()) == Some("jsonl")
            })
        };
        assert_eq!(list(dir.path()), vec![sub.join("a.jsonl")]);
        // Unchanged: same result from the cache.
        assert_eq!(list(dir.path()), vec![sub.join("a.jsonl")]);

        // New file in an existing dir and a new project dir are both seen
        // (sleep so coarse-mtime filesystems register the change).
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(sub.join("b.jsonl"), "{}").unwrap();
        let p2 = dir.path().join("p2");
        std::fs::create_dir_all(&p2).unwrap();
        std::fs::write(p2.join("c.jsonl"), "{}").unwrap();
        assert_eq!(
            list(dir.path()),
            vec![sub.join("a.jsonl"), sub.join("b.jsonl"), p2.join("c.jsonl")]
        );

        // Removal is seen too.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::remove_file(sub.join("a.jsonl")).unwrap();
        assert_eq!(
            list(dir.path()),
            vec![sub.join("b.jsonl"), p2.join("c.jsonl")]
        );

        // Missing root, then created.
        let missing = dir.path().join("later");
        assert!(list(&missing).is_empty());
        std::fs::create_dir_all(&missing).unwrap();
        std::fs::write(missing.join("d.jsonl"), "{}").unwrap();
        assert_eq!(list(&missing), vec![missing.join("d.jsonl")]);
    }

    #[test]
    fn collect_files_bounded_respects_max_depth() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut deep = dir.path().to_path_buf();
        for i in 0..12 {
            deep = deep.join(format!("d{i}"));
        }
        std::fs::create_dir_all(&deep).expect("mkdir");
        std::fs::write(deep.join("deep.jsonl"), "{}").expect("write");
        std::fs::write(dir.path().join("top.jsonl"), "{}").expect("write");

        let files = collect_files_with_extension(dir.path(), "jsonl", MAX_SCAN_DEPTH);
        assert_eq!(files, vec![dir.path().join("top.jsonl")]);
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
