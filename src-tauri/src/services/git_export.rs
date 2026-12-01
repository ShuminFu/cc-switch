//! Git-backed configuration repository (TS-04).
//!
//! Writes every synced record (see `sync_records`) as a readable JSON file —
//! `providers/claude/<id>.json`, `mcp/<id>.json`, ... — into a folder, and
//! commits it when the `git` CLI is available (otherwise the folder is a
//! plain export). Secrets are never written: keychain references
//! (`ccs-secret:v1:...`) stay references, plaintext secrets are blanked.
//! Importing reads the files back and upserts the records.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::database::Database;
use crate::error::AppError;
use crate::services::sync_records::{self, Record, Records};

const FILE_FORMAT: &str = "cc-switch-config-item";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct GitExportResult {
    pub path: String,
    pub written: u32,
    pub removed: u32,
    /// The `git` CLI was used (otherwise a plain folder export).
    pub git: bool,
    pub committed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct GitImportResult {
    pub imported: u32,
    pub unchanged: u32,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct GitExportSettings {
    pub enabled: bool,
    pub repo_path: String,
    pub git_available: bool,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub last_export_at: Option<i64>,
    pub last_error: Option<String>,
}

fn dir_for(kind: &str) -> &'static str {
    match kind {
        "provider" => "providers",
        "mcp" => "mcp",
        "skill" => "skills",
        "prompt" => "prompts",
        "profile" => "profiles",
        "skill_repo" => "skill-repos",
        // CL-01
        "routing_rule" => "routing-rules",
        "provider_hook" => "provider-hooks",
        "prompt_version" => "prompt-versions",
        _ => "settings",
    }
}

/// Kinds keyed by `(app, id)`: one sub-folder per app.
fn per_app(kind: &str) -> bool {
    matches!(kind, "provider" | "prompt" | "provider_hook")
}

const KIND_DIRS: &[&str] = &[
    "providers",
    "mcp",
    "skills",
    "prompts",
    "profiles",
    "skill-repos",
    "routing-rules",
    "provider-hooks",
    "prompt-versions",
    "settings",
];

fn sanitize(part: &str) -> String {
    let s: String = part
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim_matches('.').to_string();
    if s.is_empty() {
        "_".into()
    } else {
        s
    }
}

/// Relative path of a record file: `<kind dir>/[<app>/]<id>.json`. A short
/// hash suffix keeps names unique when sanitizing changed the id.
pub(crate) fn file_for(rec: &Record) -> PathBuf {
    let raw = rec.key.split_once(':').map(|(_, r)| r).unwrap_or(&rec.key);
    let parts: Vec<&str> = raw.split('/').collect();
    let mut path = PathBuf::from(dir_for(rec.kind));
    let (dirs, last) = parts.split_at(parts.len().saturating_sub(1));
    if per_app(rec.kind) {
        for d in dirs {
            path.push(sanitize(d));
        }
    }
    let name = if per_app(rec.kind) {
        last.first().copied().unwrap_or("_").to_string()
    } else {
        raw.to_string()
    };
    let clean = sanitize(&name);
    let file = if clean == name {
        format!("{clean}.json")
    } else {
        let h = super::sync_protocol::sha256_hex(rec.key.as_bytes());
        format!("{clean}-{}.json", &h[..8])
    };
    path.push(file);
    path
}

/// Blank plaintext secrets, keep keychain references.
fn redact(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                match val {
                    Value::String(s)
                        if crate::secrets::is_secret_key(k) && !crate::secrets::is_ref(s) =>
                    {
                        s.clear()
                    }
                    _ => redact(val),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        _ => {}
    }
}

/// Column value → file value: compact JSON text becomes `{"$json": ...}`
/// (readable, round-trips exactly), secrets are redacted.
fn to_file_value(col: &str, v: &Value) -> Value {
    match v {
        Value::String(s) => {
            if let Ok(mut parsed) = serde_json::from_str::<Value>(s) {
                if parsed.is_object() || parsed.is_array() {
                    let exact = serde_json::to_string(&parsed).ok().as_deref() == Some(s);
                    redact(&mut parsed);
                    if exact {
                        return json!({ "$json": parsed });
                    }
                    return Value::String(parsed.to_string());
                }
            }
            if crate::secrets::is_secret_key(col) && !crate::secrets::is_ref(s) {
                Value::String(String::new())
            } else {
                v.clone()
            }
        }
        Value::Array(items) => Value::Array(items.iter().map(|i| to_file_value(col, i)).collect()),
        Value::Object(m) if !m.contains_key("$blob") => Value::Object(
            m.iter()
                .map(|(k, v)| (k.clone(), to_file_value(k, v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn from_file_value(v: &Value) -> Value {
    match v {
        Value::Object(m) if m.len() == 1 && m.contains_key("$json") => {
            Value::String(m["$json"].to_string())
        }
        Value::Object(m) if !m.contains_key("$blob") => Value::Object(
            m.iter()
                .map(|(k, v)| (k.clone(), from_file_value(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(from_file_value).collect()),
        other => other.clone(),
    }
}

/// Records as stored (keychain references unresolved), schema-normalized.
fn stored_records(db: &Database) -> Result<Records, AppError> {
    let snapshot = db.snapshot_to_memory()?;
    Database::create_tables_on_conn(&snapshot)?;
    Database::apply_schema_migrations_on_conn(&snapshot)?;
    // Plaintext secrets go to the keychain first when it is available, so
    // the export can reference them.
    Database::protect_secrets_on_conn(&snapshot)?;
    sync_records::extract_records(&snapshot)
}

fn git_available() -> bool {
    let mut cmd = Command::new("git");
    cmd.arg("--version");
    crate::process_util::hide_console_window(&mut cmd);
    crate::process_util::output_with_timeout(&mut cmd, Duration::from_secs(10))
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn git(dir: &Path, args: &[&str]) -> Result<std::process::Output, AppError> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    crate::process_util::hide_console_window(&mut cmd);
    let out = crate::process_util::output_with_timeout(&mut cmd, Duration::from_secs(60))
        .map_err(|e| AppError::Message(format!("git {}: {e}", args.join(" "))))?;
    if !out.status.success() {
        return Err(AppError::localized(
            "git_export.git_failed",
            format!(
                "git {} 失败: {}",
                args.first().unwrap_or(&""),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
            format!(
                "git {} failed: {}",
                args.first().unwrap_or(&""),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    Ok(out)
}

fn existing_item_files(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().and_then(|x| x.to_str()) == Some("json") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    for d in KIND_DIRS {
        walk(&root.join(d), &mut out);
    }
    out
}

/// Export every record to `root` (and commit when `use_git` and git exists).
pub fn export_to(db: &Database, root: &Path, use_git: bool) -> Result<GitExportResult, AppError> {
    if root.as_os_str().is_empty() {
        return Err(AppError::localized(
            "git_export.path_required",
            "请先选择导出目录",
            "Choose a folder for the configuration repository first.",
        ));
    }
    std::fs::create_dir_all(root).map_err(|e| AppError::io(root, e))?;
    let records = stored_records(db)?;
    let mut result = GitExportResult {
        path: root.display().to_string(),
        ..Default::default()
    };
    let mut keep = std::collections::HashSet::new();
    for rec in records.values() {
        let rel = file_for(rec);
        let path = root.join(&rel);
        keep.insert(path.clone());
        let data: Map<String, Value> = rec
            .data
            .iter()
            .map(|(k, v)| (k.clone(), to_file_value(k, v)))
            .collect();
        let doc = json!({
            "format": FILE_FORMAT,
            "kind": rec.kind,
            "key": rec.key,
            "data": data,
        });
        let mut text = serde_json::to_string_pretty(&doc)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        text.push('\n');
        if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }
        crate::config::atomic_write(&path, text.as_bytes())?;
        result.written += 1;
    }
    for stale in existing_item_files(root) {
        if !keep.contains(&stale) {
            crate::config::delete_file(&stale)?;
            result.removed += 1;
        }
    }
    let readme = root.join("README.md");
    if !readme.exists() {
        crate::config::atomic_write(
            &readme,
            b"# CC Switch configuration\n\nExported by CC Switch (one JSON file per item). Secrets are never stored here:\nAPI keys are keychain references or empty. Import with Settings > Git repository > Import.\n",
        )?;
    }

    if use_git && git_available() {
        result.git = true;
        if !root.join(".git").exists() {
            git(root, &["init", "--quiet"])?;
        }
        git(root, &["add", "-A"])?;
        let status = git(root, &["status", "--porcelain"])?;
        if !status.stdout.is_empty() {
            git(
                root,
                &[
                    "-c",
                    "user.name=CC Switch",
                    "-c",
                    "user.email=cc-switch@localhost",
                    "commit",
                    "--quiet",
                    "-m",
                    &format!(
                        "Update configuration ({} changed, {} removed)",
                        result.written, result.removed
                    ),
                ],
            )?;
            result.committed = true;
        }
    }
    Ok(result)
}

/// Read every item file under `root`.
pub(crate) fn read_items(root: &Path) -> Result<(Records, Vec<String>), AppError> {
    let mut records = Records::new();
    let mut skipped = Vec::new();
    for path in existing_item_files(root) {
        let parsed = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let Some(doc) = parsed.filter(|d| d["format"] == FILE_FORMAT) else {
            skipped.push(path.display().to_string());
            continue;
        };
        let kind = doc["kind"].as_str().unwrap_or_default();
        let Some(data) = doc["data"].as_object() else {
            skipped.push(path.display().to_string());
            continue;
        };
        let data: Map<String, Value> = data
            .iter()
            .map(|(k, v)| (k.clone(), from_file_value(v)))
            .collect();
        match sync_records::record_from_data(kind, data) {
            Ok(rec) => {
                records.insert(rec.key.clone(), rec);
            }
            Err(_) => skipped.push(path.display().to_string()),
        }
    }
    Ok((records, skipped))
}

/// Import the repository at `root` into the database (upsert; records
/// missing from the repository are kept). Blank secrets never overwrite a
/// local secret.
pub fn import_from(db: &Database, root: &Path) -> Result<GitImportResult, AppError> {
    let (records, skipped) = read_items(root)?;
    let current = stored_records(db)?;
    let mut result = GitImportResult {
        skipped,
        ..Default::default()
    };
    let _w = super::webdav_auto_sync::AutoSyncSuppressionGuard::new();
    let _s = super::s3_auto_sync::AutoSyncSuppressionGuard::new();
    let conn = crate::database::lock_conn!(db.conn);
    for (key, rec) in &records {
        let rec = match current.get(key) {
            Some(cur) if cur.hash == rec.hash => {
                result.unchanged += 1;
                continue;
            }
            Some(cur) => keep_local_secrets(rec, cur)?,
            None => rec.clone(),
        };
        sync_records::upsert_record(&conn, &rec)?;
        result.imported += 1;
    }
    Ok(result)
}

/// Fill blank secret fields of `incoming` from `local`.
fn keep_local_secrets(incoming: &Record, local: &Record) -> Result<Record, AppError> {
    fn fill(target: &mut Value, source: &Value) {
        match (target, source) {
            (Value::Object(t), Value::Object(s)) => {
                for (k, tv) in t.iter_mut() {
                    if let Some(sv) = s.get(k) {
                        match tv {
                            Value::String(ts)
                                if ts.is_empty() && crate::secrets::is_secret_key(k) =>
                            {
                                if let Value::String(ss) = sv {
                                    *ts = ss.clone();
                                }
                            }
                            _ => fill(tv, sv),
                        }
                    }
                }
            }
            (Value::Array(t), Value::Array(s)) => {
                for (tv, sv) in t.iter_mut().zip(s.iter()) {
                    fill(tv, sv);
                }
            }
            _ => {}
        }
    }
    let mut data = incoming.data.clone();
    for (col, v) in data.iter_mut() {
        let (Value::String(text), Some(Value::String(local_text))) = (&*v, local.data.get(col))
        else {
            continue;
        };
        let (Ok(mut a), Ok(b)) = (
            serde_json::from_str::<Value>(text),
            serde_json::from_str::<Value>(local_text),
        ) else {
            continue;
        };
        if !a.is_object() {
            continue;
        }
        fill(&mut a, &b);
        *v = Value::String(a.to_string());
    }
    sync_records::record_from_data(incoming.kind, data)
}

// ─── Settings & automatic export ─────────────────────────────

pub fn settings() -> GitExportSettings {
    let cfg = super::sync_local::load().git_export;
    GitExportSettings {
        enabled: cfg.enabled,
        repo_path: cfg.repo_path,
        git_available: git_available(),
        last_export_at: cfg.last_export_at,
        last_error: cfg.last_error,
    }
}

pub fn set_settings(enabled: bool, repo_path: String) -> Result<GitExportSettings, AppError> {
    super::sync_local::update(|c| {
        c.git_export.enabled = enabled;
        c.git_export.repo_path = repo_path.trim().to_string();
    })?;
    Ok(settings())
}

/// Export to the configured repository and record the outcome.
pub fn export_configured(db: &Database) -> Result<GitExportResult, AppError> {
    let cfg = super::sync_local::load().git_export;
    let result = export_to(db, Path::new(&cfg.repo_path), true);
    let (at, err) = match &result {
        Ok(_) => (Some(chrono::Utc::now().timestamp_millis()), None),
        Err(e) => (cfg.last_export_at, Some(e.to_string())),
    };
    let _ = super::sync_local::update(|c| {
        c.git_export.last_export_at = at;
        c.git_export.last_error = err;
    });
    result
}

static DIRTY: AtomicBool = AtomicBool::new(false);
static WORKER: OnceLock<()> = OnceLock::new();

/// Called from the database update hook for every write.
pub fn notify_db_changed(table: &str) {
    if super::webdav_auto_sync::should_trigger_for_table(table) || table == "profiles" {
        DIRTY.store(true, Ordering::Relaxed);
    }
}

/// Export "on every change": a debounced background export while enabled.
pub fn start_worker(db: Arc<Database>) {
    if WORKER.set(()).is_err() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            if !DIRTY.swap(false, Ordering::Relaxed) {
                continue;
            }
            if !super::sync_local::load().git_export.enabled {
                continue;
            }
            let db = db.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                if let Err(e) = export_configured(&db) {
                    log::warn!("[git-export] automatic export failed: {e}");
                }
            })
            .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::sync_records::tests::add_provider;
    use serial_test::serial;

    fn db_with_data() -> Database {
        let db = Database::memory().unwrap();
        add_provider(&db, "claude", "p1", "One", "sk-live-secret-1");
        add_provider(&db, "codex", "weird/id:x", "Two", "sk-live-secret-2");
        db.set_setting("custom_flag", "on").unwrap();
        // EX-01: an MCP server with a token in env and headers.
        db.save_mcp_server(&crate::app_config::McpServer {
            id: "gh".into(),
            name: "GitHub".into(),
            server: serde_json::json!({"type": "http", "url": "https://mcp.example",
                "headers": {"Authorization": "Bearer sk-live-secret-mcp"},
                "env": {"GITHUB_TOKEN": "sk-live-secret-env"}}),
            apps: Default::default(),
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .unwrap();
        db
    }

    fn all_files(root: &Path) -> String {
        existing_item_files(root)
            .iter()
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    #[serial]
    fn export_never_writes_secrets_and_round_trips_with_the_keychain() {
        crate::secrets::install_memory_for_tests();
        let src = db_with_data();
        src.protect_all_secrets().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let res = export_to(&src, dir.path(), false).unwrap();
        assert!(res.written >= 3);
        let text = all_files(dir.path());
        assert!(!text.contains("sk-live-secret"), "no plaintext secrets");
        assert!(text.contains(crate::secrets::REF_PREFIX));
        assert!(dir.path().join("providers/claude/p1.json").exists());

        let dst = Database::memory().unwrap();
        let imported = import_from(&dst, dir.path()).unwrap();
        assert_eq!(
            imported.imported as usize,
            stored_records(&src).unwrap().len()
        );
        assert_eq!(stored_records(&dst).unwrap(), stored_records(&src).unwrap());
        let p = dst.get_provider_by_id("p1", "claude").unwrap().unwrap();
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-live-secret-1"
        );
        assert_eq!(
            dst.get_all_mcp_servers().unwrap()["gh"].server["headers"]["Authorization"],
            "Bearer sk-live-secret-mcp"
        );

        // Re-export is a no-op; a deleted item's file is removed.
        assert_eq!(export_to(&src, dir.path(), false).unwrap().written, 0);
        src.delete_provider("claude", "p1").unwrap();
        let res = export_to(&src, dir.path(), false).unwrap();
        assert_eq!(res.removed, 1);
        assert!(!dir.path().join("providers/claude/p1.json").exists());
    }

    #[test]
    #[serial]
    fn plaintext_secrets_are_blanked_without_a_keychain() {
        crate::secrets::install(Err("no keychain".into()), true);
        let src = db_with_data();
        let dir = tempfile::tempdir().unwrap();
        export_to(&src, dir.path(), false).unwrap();
        assert!(!all_files(dir.path()).contains("sk-live-secret"));
        // Importing over existing data keeps the local key.
        let imported = import_from(&src, dir.path()).unwrap();
        assert!(imported.imported >= 1);
        let p = src.get_provider_by_id("p1", "claude").unwrap().unwrap();
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-live-secret-1"
        );
    }

    #[test]
    #[serial]
    fn commits_when_git_is_available() {
        if !git_available() {
            return;
        }
        crate::secrets::install_memory_for_tests();
        let src = db_with_data();
        let dir = tempfile::tempdir().unwrap();
        let res = export_to(&src, dir.path(), true).unwrap();
        assert!(res.git && res.committed);
        let again = export_to(&src, dir.path(), true).unwrap();
        assert!(!again.committed, "nothing to commit");
        let log = git(dir.path(), &["log", "--oneline"]).unwrap();
        assert_eq!(String::from_utf8_lossy(&log.stdout).lines().count(), 1);
    }
}
