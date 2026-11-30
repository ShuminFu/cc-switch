//! Keep the previous app version for a one-click rollback (PL-10).
//!
//! Right before the updater installs a new version, the running
//! installation is copied to `<data>/rollback/previous/` together with a
//! manifest naming its version and the newest database schema it can read
//! (`SCHEMA_VERSION`). Only one previous version is kept.
//!
//! Rolling back refuses when the database has meanwhile been migrated past
//! that schema: the old version would refuse to open it (FIX-02 path,
//! `Database::init`). Otherwise the backup is put back in place:
//!
//! * macOS `.app` bundles and Linux AppImages are swapped as a whole
//!   (renaming a running bundle / file is allowed on Unix);
//! * on Windows the running executable cannot be replaced, but it can be
//!   renamed, so every file of the install folder is renamed to
//!   `*.ccs-old` and the backup copied over; leftovers are deleted on the
//!   next start.
//!
//! Delta updates are not used: see `docs/adr/0011-update-rollback.md`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppError;

const MANIFEST: &str = "manifest.json";
const BACKUP_DIR: &str = "previous";
const OLD_SUFFIX: &str = "ccs-old";
/// Installations larger than this are not copied.
const MAX_BACKUP_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallKind {
    /// macOS `.app` bundle (directory, swapped as a whole).
    MacApp,
    /// Linux AppImage (single file, swapped as a whole).
    AppImage,
    /// Windows install folder (files swapped one by one).
    WindowsDir,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallTarget {
    pub kind: InstallKind,
    /// Bundle directory, AppImage file or install folder.
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackManifest {
    pub version: String,
    /// Newest database schema the saved version can open.
    pub schema_version: i32,
    pub kind: InstallKind,
    pub install_path: PathBuf,
    /// Unix milliseconds.
    pub created_at: i64,
}

/// What the UI shows.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackInfo {
    pub version: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub created_at: i64,
    pub schema_version: i32,
    pub current_schema_version: i32,
    /// `false` when the database is newer than the saved version can read.
    pub compatible: bool,
}

pub fn rollback_dir() -> PathBuf {
    crate::config::cc_switch_data_dir().join("rollback")
}

/// The installation of the running app, if it is a kind we can restore.
pub fn detect() -> Option<InstallTarget> {
    let exe = std::env::current_exe().ok()?;
    if cfg!(target_os = "macos") {
        let bundle = exe
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))?;
        return Some(InstallTarget {
            kind: InstallKind::MacApp,
            path: bundle.to_path_buf(),
        });
    }
    if cfg!(windows) {
        return Some(InstallTarget {
            kind: InstallKind::WindowsDir,
            path: exe.parent()?.to_path_buf(),
        });
    }
    // Linux: the updater only replaces AppImages.
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from)?;
    appimage.is_file().then_some(InstallTarget {
        kind: InstallKind::AppImage,
        path: appimage,
    })
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> AppError + '_ {
    move |e| AppError::io(path, e)
}

fn tree_size(path: &Path) -> std::io::Result<u64> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        let mut total = 0;
        for entry in std::fs::read_dir(path)? {
            total += tree_size(&entry?.path())?;
        }
        Ok(total)
    } else {
        Ok(meta.len())
    }
}

/// Copy a file or directory tree, keeping symlinks as symlinks (macOS
/// frameworks rely on them).
fn copy_tree(from: &Path, to: &Path) -> Result<(), AppError> {
    let meta = std::fs::symlink_metadata(from).map_err(io(from))?;
    #[cfg(unix)]
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(from).map_err(io(from))?;
        return std::os::unix::fs::symlink(target, to).map_err(io(to));
    }
    if meta.is_dir() {
        std::fs::create_dir_all(to).map_err(io(to))?;
        for entry in std::fs::read_dir(from).map_err(io(from))? {
            let entry = entry.map_err(io(from))?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ()).map_err(io(from))
    }
}

fn remove_tree(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn backup_path(root: &Path, target_path: &Path) -> PathBuf {
    root.join(BACKUP_DIR)
        .join(target_path.file_name().unwrap_or_default())
}

/// Copy `target` into `root` as the previous version (replacing any older
/// backup) and write the manifest.
pub fn snapshot(
    target: &InstallTarget,
    root: &Path,
    version: &str,
    schema_version: i32,
) -> Result<RollbackManifest, AppError> {
    let size = tree_size(&target.path).map_err(io(&target.path))?;
    if size > MAX_BACKUP_BYTES {
        return Err(AppError::Message(format!(
            "installation is too large to keep a copy ({size} bytes)"
        )));
    }
    let _ = crate::config::delete_file(&root.join(MANIFEST));
    let dir = root.join(BACKUP_DIR);
    remove_tree(&dir).map_err(io(&dir))?;
    std::fs::create_dir_all(&dir).map_err(io(&dir))?;
    copy_tree(&target.path, &backup_path(root, &target.path))?;
    let manifest = RollbackManifest {
        version: version.to_string(),
        schema_version,
        kind: target.kind,
        install_path: target.path.clone(),
        created_at: chrono::Utc::now().timestamp_millis(),
    };
    let json = serde_json::to_vec_pretty(&manifest)
        .map_err(|source| AppError::JsonSerialize { source })?;
    crate::config::atomic_write(&root.join(MANIFEST), &json)?;
    Ok(manifest)
}

/// Saved previous version, if its copy is still there.
pub fn load_manifest(root: &Path) -> Option<RollbackManifest> {
    let text = std::fs::read_to_string(root.join(MANIFEST)).ok()?;
    let m: RollbackManifest = serde_json::from_str(&text).ok()?;
    backup_path(root, &m.install_path).exists().then_some(m)
}

pub fn info(root: &Path, current_schema: i32) -> Option<RollbackInfo> {
    load_manifest(root).map(|m| RollbackInfo {
        compatible: current_schema <= m.schema_version,
        version: m.version,
        created_at: m.created_at,
        schema_version: m.schema_version,
        current_schema_version: current_schema,
    })
}

fn old_name(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{OLD_SUFFIX}"));
    path.with_file_name(name)
}

/// Swap a whole bundle / file: current → `*.ccs-old`, backup → current.
fn restore_whole(backup: &Path, target: &Path) -> Result<(), AppError> {
    let old = old_name(target);
    remove_tree(&old).map_err(io(&old))?;
    std::fs::rename(target, &old).map_err(io(target))?;
    if let Err(e) = copy_tree(backup, target) {
        let _ = remove_tree(target);
        let _ = std::fs::rename(&old, target);
        return Err(e);
    }
    let _ = remove_tree(&old);
    Ok(())
}

/// Windows: rename every current file to `*.ccs-old` (allowed for the
/// running exe), then copy the backup's files in.
fn restore_overlay(backup: &Path, target: &Path) -> Result<(), AppError> {
    let mut renamed: Vec<(PathBuf, PathBuf)> = Vec::new();
    let undo = |renamed: &[(PathBuf, PathBuf)]| {
        for (orig, old) in renamed.iter().rev() {
            let _ = remove_tree(orig);
            let _ = std::fs::rename(old, orig);
        }
    };
    let entries: Vec<_> = std::fs::read_dir(target)
        .map_err(io(target))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| !p.to_string_lossy().ends_with(OLD_SUFFIX))
        .collect();
    for path in entries {
        let old = old_name(&path);
        if let Err(e) = remove_tree(&old).and_then(|()| std::fs::rename(&path, &old)) {
            undo(&renamed);
            return Err(AppError::io(&path, e));
        }
        renamed.push((path, old));
    }
    for entry in std::fs::read_dir(backup).map_err(io(backup))? {
        let entry = entry.map_err(io(backup))?;
        if let Err(e) = copy_tree(&entry.path(), &target.join(entry.file_name())) {
            undo(&renamed);
            return Err(e);
        }
    }
    // Deleting the renamed running exe fails on Windows; `cleanup_leftovers`
    // removes it on the next start.
    for (_, old) in &renamed {
        let _ = remove_tree(old);
    }
    Ok(())
}

/// Put the saved version back. Refuses when the database is newer than
/// the saved version can read. On success the backup is consumed.
pub fn restore(root: &Path, current_schema: i32) -> Result<RollbackManifest, AppError> {
    let manifest = load_manifest(root).ok_or_else(|| {
        AppError::localized(
            "update.rollback_unavailable",
            "没有可回滚的旧版本",
            "No previous version is available",
        )
    })?;
    if current_schema > manifest.schema_version {
        return Err(AppError::localized(
            "update.rollback_schema_newer",
            format!(
                "数据库已升级到 v{current_schema}，而 {} 只能读取到 v{}，无法回滚。升级前的数据库备份位于 backups 目录。",
                manifest.version, manifest.schema_version
            ),
            format!(
                "The database was upgraded to v{current_schema}, but {} can only read up to v{}, so it cannot be rolled back. A copy of the database from before the upgrade is in the backups folder.",
                manifest.version, manifest.schema_version
            ),
        ));
    }
    let backup = backup_path(root, &manifest.install_path);
    match manifest.kind {
        InstallKind::MacApp | InstallKind::AppImage => {
            restore_whole(&backup, &manifest.install_path)?
        }
        InstallKind::WindowsDir => restore_overlay(&backup, &manifest.install_path)?,
    }
    let _ = crate::config::delete_file(&root.join(MANIFEST));
    let _ = remove_tree(&root.join(BACKUP_DIR));
    Ok(manifest)
}

/// Remove `*.ccs-old` files a Windows rollback could not delete.
pub fn cleanup_leftovers(target: &InstallTarget) {
    if target.kind != InstallKind::WindowsDir {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(&target.path) {
        for entry in entries.flatten() {
            if entry.path().to_string_lossy().ends_with(OLD_SUFFIX) {
                let _ = remove_tree(&entry.path());
            }
        }
    }
}

/// Called right before an update is installed. Never fails the update.
pub fn snapshot_before_update() {
    let Some(target) = detect() else {
        log::info!("[rollback] this installation type cannot be rolled back; no copy kept");
        return;
    };
    match snapshot(
        &target,
        &rollback_dir(),
        env!("CARGO_PKG_VERSION"),
        crate::database::SCHEMA_VERSION,
    ) {
        Ok(m) => log::info!("[rollback] kept v{} for rollback", m.version),
        Err(e) => log::warn!("[rollback] could not keep the previous version: {e}"),
    }
}

#[cfg(test)]
#[path = "rollback_tests.rs"]
mod tests;
