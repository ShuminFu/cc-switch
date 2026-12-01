//! In-app log viewer backend (PLAT-F2).
//!
//! Reads the tail of `<app_config_dir>/logs/cc-switch.log` (or the previous
//! run's `cc-switch.prev.log`), splits it into entries, filters them by level
//! and search text and returns them redacted.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

/// Bytes read from the end of the log file.
pub const TAIL_BYTES: u64 = 2 * 1024 * 1024;
const DEFAULT_LIMIT: usize = 500;
const MAX_LIMIT: usize = 5000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, specta::Type, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum LogSource {
    #[default]
    Current,
    Previous,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Default)]
#[serde(rename_all = "camelCase")]
pub struct LogQuery {
    /// Lowest level to include (`error`, `warn`, `info`, `debug`, `trace`).
    pub min_level: Option<String>,
    /// Case-insensitive text the entry must contain.
    pub search: Option<String>,
    /// Most recent entries to return (default 500, at most 5000).
    pub limit: Option<u32>,
    pub source: Option<LogSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// `YYYY-MM-DD HH:MM:SS`, when the line carried a timestamp.
    pub timestamp: Option<String>,
    /// Upper-case level (`INFO`, …).
    pub level: Option<String>,
    pub target: Option<String>,
    /// Redacted message (continuation lines joined with `\n`).
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LogTail {
    /// Path of the file read (home shown as `~`).
    pub file: String,
    pub exists: bool,
    pub lines: Vec<LogLine>,
    /// Entries that matched before `limit` was applied.
    pub matched: u32,
    /// The file was larger than what was read.
    pub truncated: bool,
}

static LINE_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^\[(\d{4}-\d{2}-\d{2})\]\[(\d{2}:\d{2}:\d{2})\]\[([^\]]*)\]\[([^\]]*)\] ?(.*)$")
        .expect("valid log line pattern")
});

/// Rank of a level name, higher = more verbose; `None` for unknown names.
pub fn level_rank(level: &str) -> Option<u8> {
    match level.to_ascii_lowercase().as_str() {
        "error" => Some(1),
        "warn" | "warning" => Some(2),
        "info" => Some(3),
        "debug" => Some(4),
        "trace" => Some(5),
        _ => None,
    }
}

/// Split log text into entries. Lines without the `[date][time][level][target]`
/// prefix (multi-line messages, backtraces) belong to the entry before them.
pub fn parse_entries(text: &str) -> Vec<LogLine> {
    let mut out: Vec<LogLine> = Vec::new();
    for raw in text.lines() {
        if let Some(caps) = LINE_RE.captures(raw) {
            // tauri-plugin-log writes [level][target] with a timezone strategy and
            // [target][level] without one: accept either order.
            let (a, b) = (caps[3].to_string(), caps[4].to_string());
            let (level, target) = if level_rank(&a).is_some() {
                (a, b)
            } else {
                (b, a)
            };
            out.push(LogLine {
                timestamp: Some(format!("{} {}", &caps[1], &caps[2])),
                level: Some(level.to_ascii_uppercase()),
                target: Some(target),
                message: caps[5].to_string(),
            });
        } else if let Some(last) = out.last_mut() {
            last.message.push('\n');
            last.message.push_str(raw);
        } else if !raw.trim().is_empty() {
            out.push(LogLine {
                timestamp: None,
                level: None,
                target: None,
                message: raw.to_string(),
            });
        }
    }
    out
}

/// Apply the query's level / search filter and limit; messages are redacted
/// before searching, so a search can't probe for a hidden secret.
pub fn filter_entries(entries: Vec<LogLine>, query: &LogQuery) -> (Vec<LogLine>, u32) {
    let max_rank = query.min_level.as_deref().and_then(level_rank);
    let needle = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let limit = query
        .limit
        .map(|l| (l as usize).clamp(1, MAX_LIMIT))
        .unwrap_or(DEFAULT_LIMIT);

    let mut matched: Vec<LogLine> = entries
        .into_iter()
        .map(|mut line| {
            line.message = super::redact_text(&line.message);
            line
        })
        .filter(|line| match (max_rank, line.level.as_deref()) {
            (Some(max), Some(level)) => level_rank(level).is_none_or(|r| r <= max),
            _ => true,
        })
        .filter(|line| match &needle {
            Some(n) => {
                line.message.to_lowercase().contains(n)
                    || line
                        .target
                        .as_deref()
                        .is_some_and(|t| t.to_lowercase().contains(n))
            }
            None => true,
        })
        .collect();
    let total = matched.len() as u32;
    if matched.len() > limit {
        matched.drain(..matched.len() - limit);
    }
    (matched, total)
}

/// Read up to `max` bytes from the end of `path`, starting at a line boundary.
/// Returns the text and whether the file was longer.
pub fn read_tail(path: &Path, max: u64) -> std::io::Result<(String, bool)> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let truncated = len > max;
    if truncated {
        file.seek(SeekFrom::Start(len - max))?;
    }
    let mut buf = Vec::with_capacity(len.min(max) as usize);
    file.take(max).read_to_end(&mut buf)?;
    let mut text = String::from_utf8_lossy(&buf).into_owned();
    if truncated {
        // Drop the partial first line.
        match text.find('\n') {
            Some(pos) => {
                text.drain(..=pos);
            }
            None => text.clear(),
        }
    }
    Ok((text, truncated))
}

/// Current or previous log file.
pub fn log_file(log_dir: &Path, source: LogSource) -> PathBuf {
    match source {
        LogSource::Current => log_dir.join("cc-switch.log"),
        LogSource::Previous => log_dir.join("cc-switch.prev.log"),
    }
}

/// Read, parse, filter and redact the log tail.
pub fn query_log(log_dir: &Path, query: &LogQuery) -> LogTail {
    let path = log_file(log_dir, query.source.unwrap_or_default());
    let file = super::redact_text(&path.to_string_lossy());
    match read_tail(&path, TAIL_BYTES) {
        Ok((text, truncated)) => {
            let (lines, matched) = filter_entries(parse_entries(&text), query);
            LogTail {
                file,
                exists: true,
                lines,
                matched,
                truncated,
            }
        }
        Err(_) => LogTail {
            file,
            exists: false,
            lines: Vec::new(),
            matched: 0,
            truncated: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
[2026-12-01][10:00:00][INFO][cc_switch_lib::proxy] proxy started on 127.0.0.1:15721
[2026-12-01][10:00:01][WARN][cc_switch_lib::tray] tray rebuild slow
[2026-12-01][10:00:02][DEBUG][cc_switch_lib::forwarder] header Authorization: Bearer abcdefghijklmnopqrstuvwxyz012345
[2026-12-01][10:00:03][ERROR][cc_switch_lib::config] failed to parse
  at line 3
  column 7
[2026-12-01][10:00:04][TRACE][hyper] noise
";

    #[test]
    fn parses_entries_and_joins_continuation_lines() {
        let entries = parse_entries(SAMPLE);
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].level.as_deref(), Some("INFO"));
        assert_eq!(entries[0].target.as_deref(), Some("cc_switch_lib::proxy"));
        assert_eq!(entries[0].timestamp.as_deref(), Some("2026-12-01 10:00:00"));
        assert_eq!(
            entries[3].message,
            "failed to parse\n  at line 3\n  column 7"
        );
    }

    #[test]
    fn accepts_target_before_level() {
        let entries = parse_entries("[2026-12-01][10:00:00][my::target][WARN] hi\n");
        assert_eq!(entries[0].level.as_deref(), Some("WARN"));
        assert_eq!(entries[0].target.as_deref(), Some("my::target"));
    }

    #[test]
    fn filters_by_level_and_search_and_redacts() {
        let q = LogQuery {
            min_level: Some("warn".into()),
            ..Default::default()
        };
        let (lines, matched) = filter_entries(parse_entries(SAMPLE), &q);
        assert_eq!(matched, 2);
        assert_eq!(
            lines
                .iter()
                .map(|l| l.level.clone().unwrap())
                .collect::<Vec<_>>(),
            vec!["WARN", "ERROR"]
        );

        let q = LogQuery {
            search: Some("AUTHORIZATION".into()),
            ..Default::default()
        };
        let (lines, _) = filter_entries(parse_entries(SAMPLE), &q);
        assert_eq!(lines.len(), 1);
        assert!(
            !lines[0].message.contains("abcdefghijklmnop"),
            "{}",
            lines[0].message
        );

        // Searching for the secret itself finds nothing: it is redacted first.
        let q = LogQuery {
            search: Some("abcdefghijklmnop".into()),
            ..Default::default()
        };
        assert_eq!(filter_entries(parse_entries(SAMPLE), &q).1, 0);

        // Search also matches the target.
        let q = LogQuery {
            search: Some("hyper".into()),
            ..Default::default()
        };
        assert_eq!(filter_entries(parse_entries(SAMPLE), &q).1, 1);
    }

    #[test]
    fn limit_keeps_the_most_recent_entries() {
        let q = LogQuery {
            limit: Some(2),
            ..Default::default()
        };
        let (lines, matched) = filter_entries(parse_entries(SAMPLE), &q);
        assert_eq!(matched, 5);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].level.as_deref(), Some("TRACE"));
    }

    #[test]
    fn read_tail_starts_at_a_line_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cc-switch.log");
        std::fs::write(&path, "first line\nsecond line\nthird\n").unwrap();
        let (text, truncated) = read_tail(&path, 15).unwrap();
        assert!(truncated);
        assert_eq!(text, "third\n");
        let (text, truncated) = read_tail(&path, 1000).unwrap();
        assert!(!truncated);
        assert!(text.starts_with("first line"));
    }

    #[test]
    fn query_log_reports_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let tail = query_log(dir.path(), &LogQuery::default());
        assert!(!tail.exists);
        std::fs::write(dir.path().join("cc-switch.prev.log"), SAMPLE).unwrap();
        let tail = query_log(
            dir.path(),
            &LogQuery {
                source: Some(LogSource::Previous),
                ..Default::default()
            },
        );
        assert!(tail.exists);
        assert_eq!(tail.lines.len(), 5);
    }
}
