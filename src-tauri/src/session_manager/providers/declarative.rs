//! Sessions of declarative apps (CA-22).
//!
//! A spec's `sessions` section names JSON Lines files by a home-relative glob
//! and the field paths of role, text, timestamp and session id. Each file is
//! one session. Lines that are not JSON objects are skipped and counted
//! (`SessionMeta::skipped_lines`); lines without a role or text (metadata
//! records) are ignored. Files are only read: CC Switch did not write them,
//! so it does not delete them either (ADR-0014).

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::utils::{extract_text, parse_timestamp_to_ms, truncate_summary, TITLE_MAX_CHARS};
use crate::services::declarative_apps::spec::{check_declared_path, SessionsSpec};
use crate::services::declarative_apps::AppSpec;
use crate::session_manager::{SessionMessage, SessionMeta};

/// Upper bounds for one app: files matched and directory depth walked.
const MAX_FILES: usize = 2000;
const MAX_DEPTH: usize = 12;

/// Specs with a `sessions` section (built-in and enabled plugins), read
/// from the database the session index is attached to.
pub fn specs() -> Vec<AppSpec> {
    let Some(db) = crate::session_manager::search::attached_db() else {
        return Vec::new();
    };
    crate::services::declarative_apps::specs(&db)
        .into_iter()
        .map(|(s, _)| s)
        .filter(|s| s.sessions.is_some())
        .collect()
}

pub fn find(specs: &[AppSpec], provider_id: &str) -> Option<(AppSpec, SessionsSpec)> {
    specs
        .iter()
        .find(|s| s.id == provider_id)
        .and_then(|s| s.sessions.clone().map(|sessions| (s.clone(), sessions)))
}

fn segments(sessions: &SessionsSpec) -> Option<Vec<String>> {
    let rel = check_declared_path(&sessions.glob).ok()?;
    Some(
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect(),
    )
}

/// The folder searched: the glob's literal leading folders under home.
pub fn root(sessions: &SessionsSpec) -> Option<PathBuf> {
    let segs = segments(sessions)?;
    let mut dir = crate::config::get_home_dir();
    for seg in segs.iter().take(segs.len() - 1) {
        if seg.contains('*') {
            break;
        }
        dir.push(seg);
    }
    Some(dir)
}

/// `*` matches any run of characters within one name.
fn wildcard(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ni < n.len() {
        if pi < p.len() && p[pi] != '*' && p[pi] == n[ni] {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

/// Whether home-relative `path` segments match the glob segments.
fn matches(pattern: &[String], path: &[String]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((seg, rest)) if seg == "**" => {
            (0..=path.len()).any(|skip| matches(rest, &path[skip..]))
        }
        Some((seg, rest)) => path
            .split_first()
            .is_some_and(|(name, tail)| wildcard(seg, name) && matches(rest, tail)),
    }
}

fn is_plain(path: &Path, dir: bool) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| if dir { m.is_dir() } else { m.is_file() })
}

fn walk(dir: &Path, pattern: &[String], depth: usize, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_FILES || depth > MAX_DEPTH {
        return;
    }
    let Some((seg, rest)) = pattern.split_first() else {
        return;
    };
    if seg == "**" {
        walk(dir, rest, depth, out);
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    names.sort();
    for (name, path) in names {
        if out.len() >= MAX_FILES {
            return;
        }
        if seg == "**" {
            if is_plain(&path, true) {
                walk(&path, pattern, depth + 1, out);
            }
        } else if wildcard(seg, &name) {
            if rest.is_empty() {
                if is_plain(&path, false) {
                    out.push(path);
                }
            } else if is_plain(&path, true) {
                walk(&path, rest, depth + 1, out);
            }
        }
    }
}

/// Session files of one spec (symlinks and protected locations skipped).
pub fn files(sessions: &SessionsSpec) -> Vec<PathBuf> {
    let (Some(segs), Some(root)) = (segments(sessions), root(sessions)) else {
        return Vec::new();
    };
    let home = crate::config::get_home_dir();
    let literal = root
        .strip_prefix(&home)
        .map(|p| p.components().count())
        .unwrap_or(0);
    let mut out = Vec::new();
    walk(&root, &segs[literal..], 0, &mut out);
    out.retain(|p| {
        p.strip_prefix(&home)
            .ok()
            .and_then(|rel| rel.to_str())
            .is_some_and(|rel| {
                check_declared_path(&format!("~/{}", rel.replace('\\', "/"))).is_ok()
            })
    });
    out
}

/// Whether `path` (already inside the root) is one of the spec's files.
pub fn is_session_file(sessions: &SessionsSpec, path: &Path) -> bool {
    let Some(segs) = segments(sessions) else {
        return false;
    };
    let home = crate::config::get_home_dir();
    let home = home.canonicalize().unwrap_or(home);
    let Ok(rel) = path.strip_prefix(&home) else {
        return false;
    };
    let parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    matches(&segs, &parts)
}

fn field<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(value, |v, seg| match v {
        Value::Object(map) => map.get(seg),
        Value::Array(items) => seg.parse::<usize>().ok().and_then(|i| items.get(i)),
        _ => None,
    })
}

/// A parsed session file.
#[derive(Debug, Default)]
pub struct ParsedSession {
    pub messages: Vec<SessionMessage>,
    pub session_id: Option<String>,
    /// Lines that are not JSON objects.
    pub skipped: usize,
}

pub fn parse_file(sessions: &SessionsSpec, path: &Path) -> Result<ParsedSession, String> {
    let file = File::open(path).map_err(|e| format!("Failed to open session file: {e}"))?;
    let mut out = ParsedSession::default();
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else {
            out.skipped += 1;
            continue;
        };
        if line.trim().is_empty() {
            continue;
        }
        let value = match serde_json::from_str::<Value>(&line) {
            Ok(v @ Value::Object(_)) => v,
            _ => {
                out.skipped += 1;
                continue;
            }
        };
        if out.session_id.is_none() {
            out.session_id = sessions
                .session_id
                .as_deref()
                .and_then(|p| field(&value, p))
                .and_then(|v| match v {
                    Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
                    Value::Number(n) => Some(n.to_string()),
                    _ => None,
                });
        }
        let role = field(&value, &sessions.role).and_then(Value::as_str);
        let content = field(&value, &sessions.text)
            .map(extract_text)
            .unwrap_or_default();
        let (Some(role), false) = (role, content.trim().is_empty()) else {
            continue;
        };
        let ts = sessions
            .timestamp
            .as_deref()
            .and_then(|p| field(&value, p))
            .and_then(parse_timestamp_to_ms);
        out.messages.push(SessionMessage {
            role: role.to_string(),
            content,
            ts,
            parts: Vec::new(),
        });
    }
    Ok(out)
}

fn file_mtime_ms(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let ms = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    i64::try_from(ms).ok()
}

pub fn meta_for(app_id: &str, sessions: &SessionsSpec, path: &Path) -> Option<SessionMeta> {
    let parsed = parse_file(sessions, path).ok()?;
    if parsed.messages.is_empty() {
        return None;
    }
    let session_id = parsed.session_id.clone().unwrap_or_else(|| {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    let first_user = parsed
        .messages
        .iter()
        .find(|m| m.role == "user")
        .or_else(|| parsed.messages.first())
        .map(|m| truncate_summary(&m.content, TITLE_MAX_CHARS));
    let created_at = parsed.messages.iter().find_map(|m| m.ts);
    let last_active_at = parsed
        .messages
        .iter()
        .rev()
        .find_map(|m| m.ts)
        .or_else(|| file_mtime_ms(path));
    Some(SessionMeta {
        provider_id: app_id.to_string(),
        session_id,
        title: first_user.clone(),
        summary: first_user,
        project_dir: None,
        created_at,
        last_active_at,
        source_path: Some(path.display().to_string()),
        resume_command: None,
        skipped_lines: (parsed.skipped > 0).then_some(parsed.skipped),
    })
}

/// Sessions of every spec (unchanged files come from the session index).
pub fn scan(specs: &[AppSpec]) -> Vec<SessionMeta> {
    let mut out = Vec::new();
    for spec in specs {
        let Some(sessions) = &spec.sessions else {
            continue;
        };
        for path in files(sessions) {
            if let Some(meta) = crate::session_manager::index::cached(&spec.id, &path, || {
                meta_for(&spec.id, sessions, &path)
            }) {
                out.push(meta);
            }
        }
    }
    out
}

pub fn load_messages(sessions: &SessionsSpec, path: &Path) -> Result<Vec<SessionMessage>, String> {
    if !is_session_file(sessions, path) {
        return Err(format!(
            "Session source path does not match the app's sessions: {}",
            path.display()
        ));
    }
    parse_file(sessions, path).map(|p| p.messages)
}
