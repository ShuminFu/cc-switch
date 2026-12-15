use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

use crate::config::write_text_file;
use crate::openclaw_config::get_workspace_dir;

/// The agent workspace as configured by `agents.defaults.workspace` in
/// openclaw.json (CCS-232).
fn workspace_dir() -> Result<PathBuf, String> {
    get_workspace_dir().map_err(|e| e.to_string())
}

/// Resolved workspace and daily-memory directories, shown in the panel headers.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenClawWorkspaceDirs {
    pub workspace: String,
    pub memory: String,
}

#[tauri::command]
pub async fn get_openclaw_workspace_dir() -> Result<OpenClawWorkspaceDirs, String> {
    let workspace = workspace_dir()?;
    Ok(OpenClawWorkspaceDirs {
        memory: workspace.join("memory").to_string_lossy().into_owned(),
        workspace: workspace.to_string_lossy().into_owned(),
    })
}

/// Allowed workspace filenames (whitelist for security)
const ALLOWED_FILES: &[&str] = &[
    "AGENTS.md",
    "SOUL.md",
    "USER.md",
    "IDENTITY.md",
    "TOOLS.md",
    "MEMORY.md",
    "HEARTBEAT.md",
    "BOOTSTRAP.md",
    "BOOT.md",
];

fn validate_filename(filename: &str) -> Result<(), String> {
    if !ALLOWED_FILES.contains(&filename) {
        return Err(format!(
            "Invalid workspace filename: {filename}. Allowed: {}",
            ALLOWED_FILES.join(", ")
        ));
    }
    Ok(())
}

// --- Daily memory files (memory/YYYY-MM-DD.md) ---

static DAILY_MEMORY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}\.md$").unwrap());

fn validate_daily_memory_filename(filename: &str) -> Result<(), String> {
    if !DAILY_MEMORY_RE.is_match(filename) {
        return Err(format!(
            "Invalid daily memory filename: {filename}. Expected: YYYY-MM-DD.md"
        ));
    }
    Ok(())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyMemoryFileInfo {
    pub filename: String,
    pub date: String,
    pub size_bytes: u64,
    pub modified_at: u64,
    pub preview: String,
}

// --- Daily memory commands ---

/// List all daily memory files under `workspace/memory/`.
#[tauri::command]
pub async fn list_daily_memory_files() -> Result<Vec<DailyMemoryFileInfo>, String> {
    let memory_dir = workspace_dir()?.join("memory");

    if !memory_dir.exists() {
        return Ok(Vec::new());
    }

    let mut files: Vec<DailyMemoryFileInfo> = Vec::new();

    let entries = std::fs::read_dir(&memory_dir)
        .map_err(|e| format!("Failed to read memory directory: {e}"))?;

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".md") {
            continue;
        }

        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if !meta.is_file() {
            continue;
        }

        let date = name.trim_end_matches(".md").to_string();

        let size_bytes = meta.len();
        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let preview = std::fs::read_to_string(entry.path())
            .unwrap_or_default()
            .chars()
            .take(200)
            .collect::<String>();

        files.push(DailyMemoryFileInfo {
            filename: name,
            date,
            size_bytes,
            modified_at,
            preview,
        });
    }

    // Sort by filename descending (newest date first, YYYY-MM-DD.md)
    files.sort_by(|a, b| b.filename.cmp(&a.filename));

    Ok(files)
}

/// Read a daily memory file.
#[tauri::command]
pub async fn read_daily_memory_file(filename: String) -> Result<Option<String>, String> {
    validate_daily_memory_filename(&filename)?;

    let path = workspace_dir()?.join("memory").join(&filename);

    if !path.exists() {
        return Ok(None);
    }

    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|e| format!("Failed to read daily memory file {filename}: {e}"))
}

/// Write a daily memory file (atomic write).
#[tauri::command]
pub async fn write_daily_memory_file(filename: String, content: String) -> Result<(), String> {
    validate_daily_memory_filename(&filename)?;

    let memory_dir = workspace_dir()?.join("memory");

    std::fs::create_dir_all(&memory_dir)
        .map_err(|e| format!("Failed to create memory directory: {e}"))?;

    let path = memory_dir.join(&filename);

    write_text_file(&path, &content)
        .map_err(|e| format!("Failed to write daily memory file {filename}: {e}"))
}

/// Find the largest index `<= i` that is a valid UTF-8 char boundary.
/// Equivalent to the unstable `str::floor_char_boundary` (stabilized in 1.91).
fn floor_char_boundary(s: &str, mut i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Find the smallest index `>= i` that is a valid UTF-8 char boundary.
/// Equivalent to the unstable `str::ceil_char_boundary` (stabilized in 1.91).
fn ceil_char_boundary(s: &str, mut i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    while !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// Search result for daily memory full-text search.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyMemorySearchResult {
    pub filename: String,
    pub date: String,
    pub size_bytes: u64,
    pub modified_at: u64,
    pub snippet: String,
    pub match_count: usize,
}

/// Full-text search across all daily memory files.
///
/// Performs case-insensitive search on both the date field and file content.
/// Returns results sorted by filename descending (newest first), each with a
/// snippet showing ~120 characters of context around the first match.
#[tauri::command]
pub async fn search_daily_memory_files(
    query: String,
) -> Result<Vec<DailyMemorySearchResult>, String> {
    let memory_dir = workspace_dir()?.join("memory");

    if !memory_dir.exists() || query.is_empty() {
        return Ok(Vec::new());
    }

    let query_lower = query.to_lowercase();
    let mut results: Vec<DailyMemorySearchResult> = Vec::new();

    let entries = std::fs::read_dir(&memory_dir)
        .map_err(|e| format!("Failed to read memory directory: {e}"))?;

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".md") {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) if m.is_file() => m,
            _ => continue,
        };

        let date = name.trim_end_matches(".md").to_string();
        let content = std::fs::read_to_string(entry.path()).unwrap_or_default();
        let content_lower = content.to_lowercase();

        // Count matches in content
        let content_matches: Vec<usize> = content_lower
            .match_indices(&query_lower)
            .map(|(i, _)| i)
            .collect();

        // Also check date field
        let date_matches = date.to_lowercase().contains(&query_lower);

        if content_matches.is_empty() && !date_matches {
            continue;
        }

        // Build snippet around first content match (~120 chars of context)
        let snippet = if let Some(&first_pos) = content_matches.first() {
            let start = if first_pos > 50 {
                floor_char_boundary(&content, first_pos - 50)
            } else {
                0
            };
            let end = ceil_char_boundary(&content, (first_pos + 70).min(content.len()));
            let mut s = String::new();
            if start > 0 {
                s.push_str("...");
            }
            s.push_str(&content[start..end]);
            if end < content.len() {
                s.push_str("...");
            }
            s
        } else {
            // Date-only match — use beginning of file as preview
            let end = ceil_char_boundary(&content, 120.min(content.len()));
            let mut s = content[..end].to_string();
            if end < content.len() {
                s.push_str("...");
            }
            s
        };

        let size_bytes = meta.len();
        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        results.push(DailyMemorySearchResult {
            filename: name,
            date,
            size_bytes,
            modified_at,
            snippet,
            match_count: content_matches.len(),
        });
    }

    // Sort by filename descending (newest date first)
    results.sort_by(|a, b| b.filename.cmp(&a.filename));

    Ok(results)
}

/// Delete a daily memory file (idempotent).
#[tauri::command]
pub async fn delete_daily_memory_file(filename: String) -> Result<(), String> {
    validate_daily_memory_filename(&filename)?;

    let path = workspace_dir()?.join("memory").join(&filename);

    if path.exists() {
        std::fs::remove_file(&path)
            .map_err(|e| format!("Failed to delete daily memory file {filename}: {e}"))?;
    }

    Ok(())
}

// --- Workspace file commands ---

/// Read an OpenClaw workspace file content.
/// Returns None if the file does not exist.
#[tauri::command]
pub async fn read_workspace_file(filename: String) -> Result<Option<String>, String> {
    validate_filename(&filename)?;

    let path = workspace_dir()?.join(&filename);

    if !path.exists() {
        return Ok(None);
    }

    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|e| format!("Failed to read workspace file {filename}: {e}"))
}

/// What the workspace panel needs to know about a file without reading it
/// (CCS-291).
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileStatus {
    pub filename: String,
    pub exists: bool,
    pub size_bytes: Option<u64>,
    /// Last modification, in seconds since the Unix epoch.
    pub modified_at: Option<u64>,
    /// Why the file can't be read. `None` for readable and for missing files,
    /// so a read failure is never reported as "missing".
    pub error: Option<String>,
}

fn workspace_file_status_in(dir: &Path, filename: &str) -> WorkspaceFileStatus {
    let path = dir.join(filename);
    let mut status = WorkspaceFileStatus {
        filename: filename.to_string(),
        exists: false,
        size_bytes: None,
        modified_at: None,
        error: None,
    };
    let meta = match std::fs::metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return status,
        Err(e) => {
            status.error = Some(e.to_string());
            return status;
        }
    };
    status.exists = true;
    status.size_bytes = Some(meta.len());
    status.modified_at = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    if !meta.is_file() {
        status.error = Some("not a regular file".to_string());
    } else if let Err(e) = std::fs::File::open(&path) {
        // Opening checks read access without reading the content.
        status.error = Some(e.to_string());
    }
    status
}

/// Existence, size and modification time of workspace files, from metadata
/// only, so the panel does not read every file in full (CCS-291).
#[tauri::command]
pub async fn workspace_file_status(
    filenames: Vec<String>,
) -> Result<Vec<WorkspaceFileStatus>, String> {
    for filename in &filenames {
        validate_filename(filename)?;
    }
    let dir = workspace_dir()?;
    Ok(filenames
        .iter()
        .map(|filename| workspace_file_status_in(&dir, filename))
        .collect())
}

/// Write content to an OpenClaw workspace file (atomic write).
/// Creates the workspace directory if it does not exist.
#[tauri::command]
pub async fn write_workspace_file(filename: String, content: String) -> Result<(), String> {
    validate_filename(&filename)?;

    let dir = workspace_dir()?;

    // Ensure workspace directory exists
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create workspace directory: {e}"))?;

    let path = dir.join(&filename);

    write_text_file(&path, &content)
        .map_err(|e| format!("Failed to write workspace file {filename}: {e}"))
}

/// Open the workspace or memory directory in the system file manager.
/// `subdir`: "workspace" opens the workspace (`~/.openclaw/workspace/` unless
///           `agents.defaults.workspace` moves it), "memory" its `memory/`.
#[tauri::command]
pub async fn open_workspace_directory(handle: AppHandle, subdir: String) -> Result<bool, String> {
    let dir = match subdir.as_str() {
        "memory" => workspace_dir()?.join("memory"),
        _ => workspace_dir()?,
    };

    if !dir.exists() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create directory: {e}"))?;
    }

    handle
        .opener()
        .open_path(dir.to_string_lossy().to_string(), None::<String>)
        .map_err(|e| format!("Failed to open directory: {e}"))?;

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;
    use std::fs;

    fn write_openclaw_config(home: &crate::test_support::TestHome, source: &str) {
        let dir = home.path().join(".openclaw");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("openclaw.json"), source).unwrap();
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        tauri::async_runtime::block_on(future)
    }

    #[test]
    #[serial]
    fn workspace_files_follow_agents_defaults_workspace() {
        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        write_openclaw_config(
            &home,
            "{ agents: { defaults: { workspace: '~/ws' } }, models: { mode: 'merge', providers: {} } }",
        );
        let ws = home.path().join("ws");
        fs::create_dir_all(&ws).unwrap();
        fs::write(ws.join("AGENTS.md"), "moved agents").unwrap();

        assert_eq!(
            run(read_workspace_file("AGENTS.md".into())).unwrap(),
            Some("moved agents".to_string())
        );
        run(write_workspace_file("SOUL.md".into(), "soul".into())).unwrap();
        assert_eq!(fs::read_to_string(ws.join("SOUL.md")).unwrap(), "soul");
        run(write_daily_memory_file(
            "2026-01-02.md".into(),
            "day".into(),
        ))
        .unwrap();
        assert_eq!(
            fs::read_to_string(ws.join("memory/2026-01-02.md")).unwrap(),
            "day"
        );
        assert_eq!(run(list_daily_memory_files()).unwrap().len(), 1);
        assert!(!home.path().join(".openclaw/workspace").exists());

        let dirs = run(get_openclaw_workspace_dir()).unwrap();
        assert_eq!(PathBuf::from(dirs.workspace), ws);
        assert_eq!(PathBuf::from(dirs.memory), ws.join("memory"));
    }

    #[test]
    #[serial]
    fn workspace_defaults_to_the_openclaw_dir_and_resolves_relative_paths() {
        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let openclaw = home.path().join(".openclaw");

        // No openclaw.json at all, then one without the key.
        let dirs = run(get_openclaw_workspace_dir()).unwrap();
        assert_eq!(PathBuf::from(dirs.workspace), openclaw.join("workspace"));
        write_openclaw_config(
            &home,
            "{ agents: { defaults: { model: { primary: 'p/m' } } } }",
        );
        run(write_workspace_file("AGENTS.md".into(), "default".into())).unwrap();
        assert_eq!(
            fs::read_to_string(openclaw.join("workspace/AGENTS.md")).unwrap(),
            "default"
        );

        write_openclaw_config(&home, "{ agents: { defaults: { workspace: 'team-ws' } } }");
        let dirs = run(get_openclaw_workspace_dir()).unwrap();
        assert_eq!(PathBuf::from(dirs.workspace), openclaw.join("team-ws"));

        // An unreadable config is reported instead of guessing a directory.
        write_openclaw_config(&home, "{ agents: ");
        assert!(run(read_workspace_file("AGENTS.md".into())).is_err());
    }

    #[test]
    #[serial]
    fn file_status_comes_from_metadata_and_keeps_read_errors_apart_from_missing() {
        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let ws = home.path().join(".openclaw/workspace");
        fs::create_dir_all(ws.join("SOUL.md")).unwrap();
        fs::write(ws.join("AGENTS.md"), "agents").unwrap();

        let statuses = run(workspace_file_status(vec![
            "AGENTS.md".into(),
            "USER.md".into(),
            "SOUL.md".into(),
        ]))
        .unwrap();
        let names: Vec<_> = statuses.iter().map(|s| s.filename.as_str()).collect();
        assert_eq!(names, ["AGENTS.md", "USER.md", "SOUL.md"]);

        let agents = &statuses[0];
        assert!(agents.exists);
        assert_eq!(agents.size_bytes, Some(6));
        assert!(agents.modified_at.is_some_and(|secs| secs > 0));
        assert_eq!(agents.error, None);

        let user = &statuses[1];
        assert!(!user.exists);
        assert_eq!(user.error, None, "a missing file is not an error");

        // Something that is there but can't be read as a file is not "missing".
        let soul = &statuses[2];
        assert!(soul.exists);
        assert!(soul.error.is_some());

        // A workspace path that is a file makes every lookup fail; that is an
        // error, not nine missing files.
        write_openclaw_config(
            &home,
            "{ agents: { defaults: { workspace: '~/not-a-dir' } } }",
        );
        fs::write(home.path().join("not-a-dir"), "").unwrap();
        let statuses = run(workspace_file_status(vec!["AGENTS.md".into()])).unwrap();
        assert!(!statuses[0].exists);
        assert!(statuses[0].error.is_some());

        assert!(run(workspace_file_status(vec!["../AGENTS.md".into()])).is_err());
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn a_file_without_read_permission_is_reported_as_unreadable() {
        use std::os::unix::fs::PermissionsExt;

        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let ws = home.path().join(".openclaw/workspace");
        fs::create_dir_all(&ws).unwrap();
        let path = ws.join("MEMORY.md");
        fs::write(&path, "secret").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&path).is_ok() {
            // Running with a read override (root); nothing to observe.
            return;
        }

        let status = run(workspace_file_status(vec!["MEMORY.md".into()]))
            .unwrap()
            .remove(0);
        assert!(status.exists);
        assert_eq!(status.size_bytes, Some(6));
        assert!(status.error.is_some());
    }
}
