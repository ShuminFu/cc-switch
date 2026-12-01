//! Subagent and slash-command libraries (AG-06, AG-07).
//!
//! Items live in the database and are written to each enabled app's folder
//! (`render` has the formats). Ownership follows ADR-0014: every file CC
//! Switch writes is recorded with the hash of what was written in
//! `<config dir>/library-managed.json`. Disabling removes a file only when it
//! is recorded *and* still has that content; a file someone else wrote (or
//! edited since) is never deleted or overwritten. Importing a file adopts it:
//! it becomes an item enabled for that app and the file is recorded as ours.

pub mod render;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::app_config::AppType;
use crate::database::dao::library::{LibraryItem, LibraryKind, LibraryVersion};
use crate::database::Database;
use crate::error::AppError;

const MANAGED_FILE: &str = "library-managed.json";

/// Folder of `kind` files for `app` (user-level).
pub fn app_dir(kind: LibraryKind, app: &AppType) -> Option<PathBuf> {
    match (kind, app) {
        (LibraryKind::Agent, AppType::Claude) => {
            Some(crate::config::get_claude_config_dir().join("agents"))
        }
        (LibraryKind::Agent, AppType::OpenCode) => {
            Some(crate::opencode_config::get_opencode_dir().join("agents"))
        }
        (LibraryKind::Command, AppType::Claude) => {
            Some(crate::config::get_claude_config_dir().join("commands"))
        }
        (LibraryKind::Command, AppType::Codex) => {
            Some(crate::codex_config::get_codex_config_dir().join("prompts"))
        }
        (LibraryKind::Command, AppType::Gemini) => {
            Some(crate::gemini_config::get_gemini_dir().join("commands"))
        }
        _ => None,
    }
}

/// Folder of `kind` files for `app` inside a project (AG-01 / per project).
pub fn project_dir(kind: LibraryKind, app: &AppType, project: &Path) -> Option<PathBuf> {
    match (kind, app) {
        (LibraryKind::Agent, AppType::Claude) => Some(project.join(".claude").join("agents")),
        (LibraryKind::Agent, AppType::OpenCode) => Some(project.join(".opencode").join("agents")),
        (LibraryKind::Command, AppType::Claude) => Some(project.join(".claude").join("commands")),
        (LibraryKind::Command, AppType::Gemini) => Some(project.join(".gemini").join("commands")),
        // Codex reads custom prompts from ~/.codex/prompts only.
        _ => None,
    }
}

fn managed_path() -> PathBuf {
    crate::config::get_app_config_dir().join(MANAGED_FILE)
}

/// Absolute path → SHA-256 of the bytes CC Switch wrote there.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Managed {
    #[serde(default)]
    files: BTreeMap<String, String>,
}

fn load_managed() -> Managed {
    std::fs::read(managed_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_managed(m: &Managed) -> Result<(), AppError> {
    let bytes = serde_json::to_vec_pretty(m).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write(&managed_path(), &bytes)
}

fn hash(bytes: &[u8]) -> String {
    crate::services::sync_protocol::sha256_hex(bytes)
}

fn key(path: &Path) -> String {
    path.display().to_string()
}

fn conflict(path: &Path) -> AppError {
    AppError::localized(
        "library.file_conflict",
        format!("{} 已存在且不是 CC Switch 写入的，未覆盖", path.display()),
        format!(
            "{} exists and was not written by CC Switch; it was left alone",
            path.display()
        ),
    )
}

/// Write `contents` to `path` unless a file CC Switch does not own is there.
fn write_owned(m: &mut Managed, path: &Path, contents: &str) -> Result<(), AppError> {
    if let Ok(existing) = std::fs::read(path) {
        let ours = m.files.get(&key(path)) == Some(&hash(&existing));
        if !ours && existing != contents.as_bytes() {
            return Err(conflict(path));
        }
        if existing == contents.as_bytes() {
            m.files.insert(key(path), hash(&existing));
            return Ok(());
        }
    }
    crate::config::atomic_write(path, contents.as_bytes())?;
    m.files.insert(key(path), hash(contents.as_bytes()));
    Ok(())
}

/// Remove `path` if CC Switch wrote it and it is unchanged. Returns whether
/// a file was removed; a changed file is kept (and forgotten).
fn remove_owned(m: &mut Managed, path: &Path) -> Result<bool, AppError> {
    let Some(recorded) = m.files.remove(&key(path)) else {
        return Ok(false);
    };
    match std::fs::read(path) {
        Ok(bytes) if hash(&bytes) == recorded => {
            std::fs::remove_file(path).map_err(|e| AppError::io(path, e))?;
            Ok(true)
        }
        Ok(_) => {
            log::warn!(
                "library: {} changed since CC Switch wrote it; kept",
                path.display()
            );
            Ok(false)
        }
        Err(_) => Ok(false),
    }
}

pub fn validate_name(name: &str) -> Result<(), AppError> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !name.ends_with(".md")
        && !name.ends_with(".toml");
    if ok {
        Ok(())
    } else {
        Err(AppError::localized(
            "library.invalid_name",
            format!("名称「{name}」无效：只能包含字母、数字、-、_ 和 .，且以字母或数字开头"),
            format!(
                "Invalid name '{name}': use letters, digits, '-', '_' and '.', starting with a letter or digit"
            ),
        ))
    }
}

fn check_app(kind: LibraryKind, app: &AppType) -> Result<(), AppError> {
    if kind.apps().contains(app) {
        Ok(())
    } else {
        Err(AppError::InvalidInput(format!(
            "{} cannot use library {}s",
            app.as_str(),
            kind.as_str()
        )))
    }
}

fn enabled_apps(item: &LibraryItem) -> Vec<AppType> {
    item.apps.iter().filter_map(|a| a.parse().ok()).collect()
}

fn target(kind: LibraryKind, app: &AppType, dir: &Path, name: &str) -> PathBuf {
    dir.join(render::file_name(kind, app, name))
}

fn write_to(
    m: &mut Managed,
    kind: LibraryKind,
    app: &AppType,
    dir: &Path,
    item: &LibraryItem,
) -> Result<(), AppError> {
    let contents = render::render(kind, app, &item.name, &item.content)?;
    write_owned(m, &target(kind, app, dir, &item.name), &contents)
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// What the UI shows: the item plus its description and supported apps.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryEntry {
    #[serde(flatten)]
    #[cfg_attr(test, ts(flatten))]
    pub item: LibraryItem,
    #[cfg_attr(test, ts(optional))]
    pub description: Option<String>,
}

pub fn list(db: &Database, kind: LibraryKind) -> Result<Vec<LibraryEntry>, AppError> {
    Ok(db
        .list_library_items(kind)?
        .into_iter()
        .map(|item| LibraryEntry {
            description: render::description(&item.content),
            item,
        })
        .collect())
}

/// Create or update an item. Enabled apps are rewritten (a renamed item
/// moves its files); the app list itself is kept from the stored item.
pub fn upsert(
    db: &Database,
    kind: LibraryKind,
    mut item: LibraryItem,
) -> Result<LibraryItem, AppError> {
    validate_name(&item.name)?;
    let existing = db.get_library_item(kind, &item.id)?;
    let clash = db
        .list_library_items(kind)?
        .into_iter()
        .any(|i| i.id != item.id && i.name.eq_ignore_ascii_case(&item.name));
    if clash {
        return Err(AppError::localized(
            "library.name_exists",
            format!("已存在名为「{}」的条目", item.name),
            format!("An item named '{}' already exists", item.name),
        ));
    }
    if item.id.trim().is_empty() {
        item.id = uuid::Uuid::new_v4().to_string();
    }
    let now = now_ms();
    item.created_at = existing.as_ref().and_then(|e| e.created_at).or(Some(now));
    item.updated_at = Some(now);
    item.apps = existing
        .as_ref()
        .map(|e| e.apps.clone())
        .unwrap_or_default();
    let mut m = load_managed();
    // Write the new files first; only then remove files of an old name.
    for app in enabled_apps(&item) {
        if let Some(dir) = app_dir(kind, &app) {
            write_to(&mut m, kind, &app, &dir, &item)?;
        }
    }
    if let Some(old) = existing.as_ref().filter(|e| e.name != item.name) {
        for app in enabled_apps(old) {
            if let Some(dir) = app_dir(kind, &app) {
                remove_owned(&mut m, &target(kind, &app, &dir, &old.name))?;
            }
        }
    }
    save_managed(&m)?;
    db.save_library_item(kind, &item)?;
    let source = if existing.is_some() { "edit" } else { "create" };
    db.add_library_version(kind, &item.id, &item.content, source)?;
    Ok(item)
}

/// Enable or disable an item for one app (writes or removes its file).
pub fn set_enabled(
    db: &Database,
    kind: LibraryKind,
    id: &str,
    app: &AppType,
    enabled: bool,
) -> Result<LibraryItem, AppError> {
    check_app(kind, app)?;
    let mut item = db
        .get_library_item(kind, id)?
        .ok_or_else(|| AppError::InvalidInput(format!("{} {id} not found", kind.as_str())))?;
    let dir = app_dir(kind, app).ok_or_else(|| AppError::InvalidInput("no folder".into()))?;
    let mut m = load_managed();
    if enabled {
        write_to(&mut m, kind, app, &dir, &item)?;
        if !item.apps.iter().any(|a| a == app.as_str()) {
            item.apps.push(app.as_str().to_string());
        }
    } else {
        remove_owned(&mut m, &target(kind, app, &dir, &item.name))?;
        item.apps.retain(|a| a != app.as_str());
    }
    save_managed(&m)?;
    db.save_library_item(kind, &item)?;
    Ok(item)
}

/// Delete an item and the files CC Switch wrote for it.
pub fn delete(db: &Database, kind: LibraryKind, id: &str) -> Result<(), AppError> {
    let Some(item) = db.get_library_item(kind, id)? else {
        return Ok(());
    };
    let mut m = load_managed();
    for app in enabled_apps(&item) {
        if let Some(dir) = app_dir(kind, &app) {
            remove_owned(&mut m, &target(kind, &app, &dir, &item.name))?;
        }
    }
    save_managed(&m)?;
    db.delete_library_item(kind, id)
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryImportResult {
    pub imported: Vec<String>,
    /// Files whose name is already in the library (left alone).
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
}

/// Import the files in `app`'s folder that are not in the library yet.
/// Imported files are adopted (recorded as CC Switch's) and the item is
/// enabled for `app`; an existing name is skipped.
pub fn import_from_app(
    db: &Database,
    kind: LibraryKind,
    app: &AppType,
) -> Result<LibraryImportResult, AppError> {
    check_app(kind, app)?;
    let dir = app_dir(kind, app).ok_or_else(|| AppError::InvalidInput("no folder".into()))?;
    import_from_dir(db, kind, app, &dir)
}

fn import_from_dir(
    db: &Database,
    kind: LibraryKind,
    app: &AppType,
    dir: &Path,
) -> Result<LibraryImportResult, AppError> {
    let mut out = LibraryImportResult::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    let ext = if matches!((kind, app), (LibraryKind::Command, AppType::Gemini)) {
        "toml"
    } else {
        "md"
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == ext))
        .collect();
    paths.sort();
    let mut m = load_managed();
    for path in paths {
        let Some(name) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        if validate_name(&name).is_err() {
            out.errors.push(format!("{}: invalid name", path.display()));
            continue;
        }
        let existing = db.list_library_items(kind)?;
        if existing.iter().any(|i| i.name.eq_ignore_ascii_case(&name)) {
            out.skipped.push(name);
            continue;
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                out.errors.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let text = match String::from_utf8(bytes.clone()) {
            Ok(t) => t,
            Err(_) => {
                out.errors.push(format!("{}: not UTF-8", path.display()));
                continue;
            }
        };
        let content = if ext == "toml" {
            match render::markdown_from_gemini(&text) {
                Ok(c) => c,
                Err(e) => {
                    out.errors.push(format!("{}: {e}", path.display()));
                    continue;
                }
            }
        } else {
            text
        };
        let now = now_ms();
        let item = LibraryItem {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.clone(),
            content,
            apps: vec![app.as_str().to_string()],
            created_at: Some(now),
            updated_at: Some(now),
        };
        db.save_library_item(kind, &item)?;
        db.add_library_version(kind, &item.id, &item.content, "import")?;
        // Adopt the file as it is now.
        m.files.insert(key(&path), hash(&bytes));
        out.imported.push(name);
    }
    save_managed(&m)?;
    Ok(out)
}

pub fn versions(
    db: &Database,
    kind: LibraryKind,
    id: &str,
) -> Result<Vec<LibraryVersion>, AppError> {
    db.list_library_versions(kind, id)
}

/// Restore an older version (rewrites the enabled apps' files).
pub fn restore_version(
    db: &Database,
    kind: LibraryKind,
    id: &str,
    version_id: i64,
) -> Result<LibraryItem, AppError> {
    let version = db
        .list_library_versions(kind, id)?
        .into_iter()
        .find(|v| v.id == version_id)
        .ok_or_else(|| AppError::InvalidInput(format!("version {version_id} not found")))?;
    let mut item = db
        .get_library_item(kind, id)?
        .ok_or_else(|| AppError::InvalidInput(format!("{} {id} not found", kind.as_str())))?;
    item.content = version.content;
    let item = upsert(db, kind, item)?;
    db.add_library_version(kind, id, &item.content, "restore")?;
    Ok(item)
}

/// Write (or remove) an item in a project's folder for `app` (per-project
/// use). Ownership is recorded like for user-level files.
pub fn set_in_project(
    db: &Database,
    kind: LibraryKind,
    id: &str,
    app: &AppType,
    project: &Path,
    enabled: bool,
) -> Result<(), AppError> {
    check_app(kind, app)?;
    if !project.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "'{}' is not an existing project folder",
            project.display()
        )));
    }
    let dir = project_dir(kind, app, project)
        .ok_or_else(|| AppError::InvalidInput(format!("{} has no project folder", app.as_str())))?;
    let item = db
        .get_library_item(kind, id)?
        .ok_or_else(|| AppError::InvalidInput(format!("{} {id} not found", kind.as_str())))?;
    let mut m = load_managed();
    if enabled {
        write_to(&mut m, kind, app, &dir, &item)?;
    } else {
        remove_owned(&mut m, &target(kind, app, &dir, &item.name))?;
    }
    save_managed(&m)
}

/// Write every enabled item again (after a sync or bundle changed rows).
/// Errors (e.g. a conflicting user file) are logged, not fatal.
pub fn resync_all(db: &Database) {
    for kind in [LibraryKind::Agent, LibraryKind::Command] {
        let Ok(items) = db.list_library_items(kind) else {
            continue;
        };
        let mut m = load_managed();
        for item in &items {
            for app in enabled_apps(item) {
                if let Some(dir) = app_dir(kind, &app) {
                    if let Err(e) = write_to(&mut m, kind, &app, &dir, item) {
                        log::warn!("library: cannot write {}: {e}", item.name);
                    }
                }
            }
        }
        if let Err(e) = save_managed(&m) {
            log::warn!("library: cannot save ownership record: {e}");
        }
    }
}
