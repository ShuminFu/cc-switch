use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tempfile::{tempdir, TempDir};
use zip::write::SimpleFileOptions;
use zip::DateTime;

use crate::error::AppError;
use crate::services::skill::SkillService;

use crate::services::sync_protocol::{
    io_context_localized, localized, MAX_SYNC_ARTIFACT_BYTES, REMOTE_SKILLS_ZIP,
};

/// Maximum number of entries allowed in a zip archive.
const MAX_EXTRACT_ENTRIES: usize = 10_000;

pub(crate) struct SkillsBackup {
    _tmp: TempDir,
    backup_dir: PathBuf,
    /// The SSOT directory; for a symlinked SSOT, the link's target.
    ssot_path: PathBuf,
    existed: bool,
}

pub(crate) fn zip_skills_ssot(dest_path: &Path) -> Result<(), AppError> {
    let source = SkillService::get_ssot_dir().map_err(|e| {
        localized(
            "webdav.sync.skills_ssot_dir_failed",
            format!("获取 Skills SSOT 目录失败: {e}"),
            format!("Failed to resolve Skills SSOT directory: {e}"),
        )
    })?;
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let file = fs::File::create(dest_path).map_err(|e| AppError::io(dest_path, e))?;
    let mut writer = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());

    if source.exists() {
        let canonical_root = fs::canonicalize(&source).unwrap_or_else(|_| source.clone());
        let mut dir_stack = HashSet::from([canonical_root.clone()]);
        zip_dir_recursive(
            &canonical_root,
            &canonical_root,
            "",
            &mut writer,
            options,
            &mut dir_stack,
        )?;
    }

    writer.finish().map_err(|e| {
        localized(
            "webdav.sync.skills_zip_write_failed",
            format!("写入 skills.zip 失败: {e}"),
            format!("Failed to write skills.zip: {e}"),
        )
    })?;
    Ok(())
}

/// Writes a ZIP holding each `(name, dir)` of `entries` as the top-level folder
/// `name/` with the directory's content, read the way a sync upload reads the
/// SSOT: hidden names are skipped and symlinked content inside `dir` is stored
/// as regular entries. The archive is written to a hidden sibling of `dest`
/// and renamed into place, so a failure leaves neither a partial `dest` nor a
/// temporary file behind.
pub(crate) fn zip_dirs_to_file(entries: &[(String, PathBuf)], dest: &Path) -> Result<(), AppError> {
    let (Some(parent), Some(file_name)) = (dest.parent(), dest.file_name()) else {
        return Err(AppError::InvalidInput(format!(
            "Invalid ZIP destination: {}",
            dest.display()
        )));
    };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = parent.join(format!(
        ".{}.tmp-{}-{nanos}",
        file_name.to_string_lossy(),
        std::process::id()
    ));
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| AppError::io(&temp, e))?;

    let written = write_dirs_zip(entries, file)
        .and_then(|()| fs::rename(&temp, dest).map_err(|e| AppError::io(dest, e)));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

fn write_dirs_zip(entries: &[(String, PathBuf)], file: fs::File) -> Result<(), AppError> {
    let mut writer = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());

    for (name, dir) in entries {
        let canonical = fs::canonicalize(dir).map_err(|e| AppError::io(dir, e))?;
        let prefix = format!("{name}/");
        writer
            .add_directory(prefix.as_str(), options)
            .map_err(|e| {
                localized(
                    "webdav.sync.zip_add_directory_failed",
                    format!("写入 ZIP 目录失败: {e}"),
                    format!("Failed to write ZIP directory entry: {e}"),
                )
            })?;
        let mut dir_stack = HashSet::from([canonical.clone()]);
        zip_dir_recursive(
            &canonical,
            &canonical,
            &prefix,
            &mut writer,
            options,
            &mut dir_stack,
        )?;
    }

    let file = writer.finish().map_err(|e| {
        localized(
            "webdav.sync.zip_write_failed",
            format!("写入 ZIP 文件失败: {e}"),
            format!("Failed to write ZIP file: {e}"),
        )
    })?;
    file.sync_all().map_err(|e| {
        io_context_localized(
            "webdav.sync.zip_write_failed",
            "写入 ZIP 文件失败",
            "Failed to write ZIP file",
            e,
        )
    })
}

/// Replaces the skills SSOT with the archive's content. Top-level local entries
/// whose lowercase name is in `keep_local` and that the archive does not
/// contain are carried over into the restored SSOT instead of being deleted.
/// A symlinked SSOT keeps its link: the directory it points to is replaced.
pub(crate) fn restore_skills_zip(raw: &[u8], keep_local: &HashSet<String>) -> Result<(), AppError> {
    let tmp = tempdir().map_err(|e| {
        io_context_localized(
            "webdav.sync.skills_extract_tmpdir_failed",
            "创建 skills 解压临时目录失败",
            "Failed to create temporary directory for skills extraction",
            e,
        )
    })?;
    let zip_path = tmp.path().join(REMOTE_SKILLS_ZIP);
    fs::write(&zip_path, raw).map_err(|e| AppError::io(&zip_path, e))?;

    let file = fs::File::open(&zip_path).map_err(|e| AppError::io(&zip_path, e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| {
        localized(
            "webdav.sync.skills_zip_parse_failed",
            format!("解析 skills.zip 失败: {e}"),
            format!("Failed to parse skills.zip: {e}"),
        )
    })?;

    let extracted = tmp.path().join("skills-extracted");
    fs::create_dir_all(&extracted).map_err(|e| AppError::io(&extracted, e))?;

    if archive.len() > MAX_EXTRACT_ENTRIES {
        return Err(localized(
            "webdav.sync.skills_zip_too_many_entries",
            format!(
                "skills.zip 条目数过多（{}），上限 {MAX_EXTRACT_ENTRIES}",
                archive.len()
            ),
            format!(
                "skills.zip has too many entries ({}), limit is {MAX_EXTRACT_ENTRIES}",
                archive.len()
            ),
        ));
    }

    let mut total_bytes: u64 = 0;
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|e| {
            localized(
                "webdav.sync.skills_zip_entry_read_failed",
                format!("读取 ZIP 项失败: {e}"),
                format!("Failed to read ZIP entry: {e}"),
            )
        })?;
        let Some(safe_name) = entry.enclosed_name() else {
            continue;
        };
        let out_path = extracted.join(safe_name);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| AppError::io(&out_path, e))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }
        let mut out = fs::File::create(&out_path).map_err(|e| AppError::io(&out_path, e))?;
        let _written = copy_entry_with_total_limit(
            &mut entry,
            &mut out,
            &mut total_bytes,
            MAX_SYNC_ARTIFACT_BYTES,
            &out_path,
        )?;
    }

    let ssot = SkillService::get_ssot_dir().map_err(|e| {
        localized(
            "webdav.sync.skills_ssot_dir_failed",
            format!("获取 Skills SSOT 目录失败: {e}"),
            format!("Failed to resolve Skills SSOT directory: {e}"),
        )
    })?;
    let root = resolve_ssot_root(&ssot)?;
    replace_ssot_root(&extracted, &root, keep_local)
}

/// The directory a download rewrites: the SSOT itself, or the directory it
/// links to when the SSOT is a symlink (e.g. `~/.agents/skills` pointing into
/// a dotfiles repo), so the link and its target stay in place. A missing SSOT
/// is returned unchanged; a dangling link is an error rather than replaced.
fn resolve_ssot_root(ssot: &Path) -> Result<PathBuf, AppError> {
    match fs::symlink_metadata(ssot) {
        Ok(meta) if meta.file_type().is_symlink() => {
            fs::canonicalize(ssot).map_err(|e| match e.kind() {
                io::ErrorKind::NotFound => localized(
                    "webdav.sync.skills_ssot_dangling_link",
                    format!("Skills SSOT {} 是指向不存在位置的符号链接", ssot.display()),
                    format!(
                        "Skills SSOT {} is a symlink to a missing location",
                        ssot.display()
                    ),
                ),
                _ => AppError::io(ssot, e),
            })
        }
        _ => Ok(ssot.to_path_buf()),
    }
}

/// A hidden, unused sibling of `root` that holds the previous SSOT while a
/// download replaces it. It never names an existing path, so nothing of the
/// user's is overwritten, and a crash leaves it behind instead of losing it.
fn private_backup_path(root: &Path) -> Result<PathBuf, AppError> {
    let (Some(parent), Some(name)) = (root.parent(), root.file_name()) else {
        return Err(AppError::InvalidInput(format!(
            "Skills SSOT has no parent directory: {}",
            root.display()
        )));
    };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let base = format!(
        ".{}.sync-bak-{}-{nanos}",
        name.to_string_lossy(),
        std::process::id()
    );
    let mut candidate = parent.join(&base);
    let mut attempt = 0u32;
    while fs::symlink_metadata(&candidate).is_ok() {
        attempt += 1;
        candidate = parent.join(format!("{base}-{attempt}"));
    }
    Ok(candidate)
}

/// Swaps the extracted archive in as `root`, carrying over the previous
/// entries named in `keep_local`. Moving the previous `root` aside is the
/// first change on disk, so when that fails (e.g. `root` is a mount point)
/// nothing has been touched; any later failure puts the previous `root` back.
fn replace_ssot_root(
    extracted: &Path,
    root: &Path,
    keep_local: &HashSet<String>,
) -> Result<(), AppError> {
    let bak = if root.exists() {
        let bak = private_backup_path(root)?;
        fs::rename(root, &bak).map_err(|e| AppError::io(root, e))?;
        Some(bak)
    } else {
        None
    };

    let restored = copy_dir_recursive(extracted, root).and_then(|()| match &bak {
        Some(bak) => preserve_local_entries(bak, root, keep_local),
        None => Ok(()),
    });
    if let Err(e) = restored {
        if let Some(bak) = &bak {
            let _ = fs::remove_dir_all(root);
            if let Err(rollback_err) = fs::rename(bak, root) {
                log::error!(
                    "[WebDAV] Restoring the previous skills SSOT failed, it is kept at {}: {rollback_err}",
                    bak.display()
                );
            }
        }
        return Err(e);
    }

    if let Some(bak) = &bak {
        if let Err(e) = fs::remove_dir_all(bak) {
            log::warn!(
                "[WebDAV] Removing the previous skills SSOT {} failed: {e}",
                bak.display()
            );
        }
    }
    Ok(())
}

/// Names of the top-level entries of the skills SSOT (empty when it is missing).
pub(crate) fn ssot_top_level_names() -> Result<Vec<String>, AppError> {
    let ssot = SkillService::get_ssot_dir().map_err(|e| {
        localized(
            "webdav.sync.skills_ssot_dir_failed",
            format!("获取 Skills SSOT 目录失败: {e}"),
            format!("Failed to resolve Skills SSOT directory: {e}"),
        )
    })?;
    match fs::read_dir(&ssot) {
        Ok(entries) => entries
            .map(|entry| {
                entry
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .map_err(|e| AppError::io(&ssot, e))
            })
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(AppError::io(&ssot, e)),
    }
}

/// Moves the top-level entries of the previous SSOT (`bak`) named in
/// `keep_local` that the restored SSOT lacks (compared case-insensitively)
/// into `ssot`. On failure the entries moved so far go back to `bak`, so the
/// caller's rollback brings back the complete previous SSOT.
fn preserve_local_entries(
    bak: &Path,
    ssot: &Path,
    keep_local: &HashSet<String>,
) -> Result<(), AppError> {
    if keep_local.is_empty() {
        return Ok(());
    }

    let mut restored = HashSet::new();
    for entry in fs::read_dir(ssot).map_err(|e| AppError::io(ssot, e))? {
        let entry = entry.map_err(|e| AppError::io(ssot, e))?;
        restored.insert(entry.file_name().to_string_lossy().to_lowercase());
    }

    let mut candidates = Vec::new();
    for entry in fs::read_dir(bak).map_err(|e| AppError::io(bak, e))? {
        let name = entry.map_err(|e| AppError::io(bak, e))?.file_name();
        let lower = name.to_string_lossy().to_lowercase();
        if keep_local.contains(&lower) && !restored.contains(&lower) {
            candidates.push(name);
        }
    }
    candidates.sort();

    let mut moved = Vec::new();
    for name in &candidates {
        let from = bak.join(name);
        let to = ssot.join(name);
        match fs::rename(&from, &to) {
            Ok(()) => moved.push(name),
            Err(rename_err) => {
                log::warn!(
                    "[WebDAV] Moving local skills entry {} failed, copying it instead: {rename_err}",
                    from.display()
                );
                let copied = if from.is_dir() {
                    copy_dir_recursive(&from, &to)
                } else {
                    fs::copy(&from, &to)
                        .map(|_| ())
                        .map_err(|e| AppError::io(&to, e))
                };
                if let Err(e) = copied {
                    for name in moved {
                        let _ = fs::rename(ssot.join(name), bak.join(name));
                    }
                    return Err(e);
                }
            }
        }
    }

    if !candidates.is_empty() {
        let names: Vec<_> = candidates.iter().map(|n| n.to_string_lossy()).collect();
        log::info!(
            "[WebDAV] Kept local skills entries not managed by CC Switch: {}",
            names.join(", ")
        );
    }
    Ok(())
}

pub(crate) fn backup_current_skills() -> Result<SkillsBackup, AppError> {
    let ssot = SkillService::get_ssot_dir().map_err(|e| {
        localized(
            "webdav.sync.skills_ssot_dir_failed",
            format!("获取 Skills SSOT 目录失败: {e}"),
            format!("Failed to resolve Skills SSOT directory: {e}"),
        )
    })?;
    // A rollback clears and refills the link target, never the link itself.
    let ssot = resolve_ssot_root(&ssot)?;
    let tmp = tempdir().map_err(|e| {
        io_context_localized(
            "webdav.sync.skills_backup_tmpdir_failed",
            "创建 skills 备份临时目录失败",
            "Failed to create temporary directory for skills backup",
            e,
        )
    })?;
    let backup_dir = tmp.path().join("skills-backup");

    let existed = ssot.exists();
    if existed {
        copy_dir_recursive(&ssot, &backup_dir)?;
    }

    Ok(SkillsBackup {
        _tmp: tmp,
        backup_dir,
        ssot_path: ssot,
        existed,
    })
}

pub(crate) fn restore_skills_from_backup(backup: &SkillsBackup) -> Result<(), AppError> {
    if backup.ssot_path.exists() {
        fs::remove_dir_all(&backup.ssot_path).map_err(|e| AppError::io(&backup.ssot_path, e))?;
    }

    if backup.existed {
        copy_dir_recursive(&backup.backup_dir, &backup.ssot_path)?;
    }

    Ok(())
}

/// Archives `current` (a canonical directory inside `root`) under the logical
/// ZIP prefix `prefix`. Entry names follow the path as seen from the skills
/// root, so a symlink is stored under its own name with its target's content.
/// `dir_stack` holds the canonical directories being archived on the current
/// path; a link back into one of them would never terminate and is skipped.
fn zip_dir_recursive(
    root: &Path,
    current: &Path,
    prefix: &str,
    writer: &mut zip::ZipWriter<fs::File>,
    options: SimpleFileOptions,
    dir_stack: &mut HashSet<PathBuf>,
) -> Result<(), AppError> {
    let mut entries: Vec<_> = fs::read_dir(current)
        .map_err(|e| AppError::io(current, e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::io(current, e))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();

        if name_str.starts_with('.') {
            continue;
        }

        let real_path = match fs::canonicalize(&path) {
            Ok(p) if p.starts_with(root) => p,
            Ok(_) => {
                log::warn!(
                    "[WebDAV] Skipping symlink outside skills root: {}",
                    path.display()
                );
                continue;
            }
            Err(e) if entry.file_type().is_ok_and(|t| t.is_symlink()) => {
                log::warn!("[WebDAV] Skipping dangling symlink {}: {e}", path.display());
                continue;
            }
            Err(_) => path.clone(),
        };

        let logical = format!("{prefix}{}", name_str.replace('\\', "/"));

        if real_path.is_dir() {
            if dir_stack.contains(&real_path) {
                log::warn!(
                    "[WebDAV] Skipping symlink that loops back to {}: {}",
                    real_path.display(),
                    path.display()
                );
                continue;
            }
            let dir_prefix = format!("{logical}/");
            writer
                .add_directory(dir_prefix.as_str(), options)
                .map_err(|e| {
                    localized(
                        "webdav.sync.zip_add_directory_failed",
                        format!("写入 ZIP 目录失败: {e}"),
                        format!("Failed to write ZIP directory entry: {e}"),
                    )
                })?;
            dir_stack.insert(real_path.clone());
            let result =
                zip_dir_recursive(root, &real_path, &dir_prefix, writer, options, dir_stack);
            dir_stack.remove(&real_path);
            result?;
        } else {
            let mut file = fs::File::open(&real_path).map_err(|e| AppError::io(&real_path, e))?;
            writer.start_file(logical.as_str(), options).map_err(|e| {
                localized(
                    "webdav.sync.zip_start_file_failed",
                    format!("写入 ZIP 文件头失败: {e}"),
                    format!("Failed to start ZIP file entry: {e}"),
                )
            })?;
            io::copy(&mut file, writer).map_err(|e| {
                localized(
                    "webdav.sync.zip_write_file_failed",
                    format!("写入 ZIP 文件内容失败（{logical}）: {e}"),
                    format!("Failed to write ZIP file content ({logical}): {e}"),
                )
            })?;
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<(), AppError> {
    let mut visited = HashSet::new();
    copy_dir_recursive_inner(src, dest, &mut visited)
}

fn copy_dir_recursive_inner(
    src: &Path,
    dest: &Path,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), AppError> {
    if !src.exists() {
        return Ok(());
    }
    if !mark_visited_dir(src, visited)? {
        log::warn!(
            "[WebDAV] Skipping already visited copy path: {}",
            src.display()
        );
        return Ok(());
    }
    fs::create_dir_all(dest).map_err(|e| AppError::io(dest, e))?;
    for entry in fs::read_dir(src).map_err(|e| AppError::io(src, e))? {
        let entry = entry.map_err(|e| AppError::io(src, e))?;
        let path = entry.path();
        let dest_path = dest.join(entry.file_name());
        if entry.file_type().is_ok_and(|t| t.is_symlink()) && copy_symlink(&path, &dest_path)? {
            continue;
        }
        if path.is_dir() {
            copy_dir_recursive_inner(&path, &dest_path, visited)?;
        } else {
            fs::copy(&path, &dest_path).map_err(|e| AppError::io(&dest_path, e))?;
        }
    }
    Ok(())
}

/// Copies the symlink entry `path` of a copied tree. Returns `false` when the
/// caller should copy the link's target like a regular entry instead.
///
/// On Unix the link itself is recreated, so the SSOT backup and its rollback
/// keep links as links, including dangling ones another tool left behind.
#[cfg(unix)]
fn copy_symlink(path: &Path, dest_path: &Path) -> Result<bool, AppError> {
    let target = fs::read_link(path).map_err(|e| AppError::io(path, e))?;
    std::os::unix::fs::symlink(&target, dest_path).map_err(|e| AppError::io(dest_path, e))?;
    Ok(true)
}

/// Copies the symlink entry `path` of a copied tree. Returns `false` when the
/// caller should copy the link's target like a regular entry instead.
///
/// Elsewhere recreating links needs extra privileges, so resolvable links are
/// copied by content and dangling ones are skipped, as `zip_dir_recursive` does.
#[cfg(not(unix))]
fn copy_symlink(path: &Path, _dest_path: &Path) -> Result<bool, AppError> {
    match fs::metadata(path) {
        Ok(_) => Ok(false),
        Err(e) => {
            log::warn!("[WebDAV] Skipping dangling symlink {}: {e}", path.display());
            Ok(true)
        }
    }
}

fn mark_visited_dir(path: &Path, visited: &mut HashSet<PathBuf>) -> Result<bool, AppError> {
    let canonical = fs::canonicalize(path).map_err(|e| AppError::io(path, e))?;
    Ok(visited.insert(canonical))
}

fn copy_entry_with_total_limit<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    total_bytes: &mut u64,
    max_total_bytes: u64,
    out_path: &Path,
) -> Result<u64, AppError> {
    let mut buffer = [0u8; 16 * 1024];
    let mut written = 0u64;
    loop {
        let n = reader
            .read(&mut buffer)
            .map_err(|e| AppError::io(out_path, e))?;
        if n == 0 {
            break;
        }

        if total_bytes.saturating_add(n as u64) > max_total_bytes {
            let max_mb = max_total_bytes / 1024 / 1024;
            return Err(localized(
                "webdav.sync.skills_zip_too_large",
                format!("skills.zip 解压后体积超过上限（{max_mb} MB）"),
                format!("skills.zip extracted size exceeds limit ({max_mb} MB)"),
            ));
        }

        writer
            .write_all(&buffer[..n])
            .map_err(|e| AppError::io(out_path, e))?;
        *total_bytes += n as u64;
        written += n as u64;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::{
        copy_entry_with_total_limit, mark_visited_dir, restore_skills_zip, ssot_top_level_names,
    };
    #[cfg(unix)]
    use super::{replace_ssot_root, resolve_ssot_root};
    use crate::app_config::{AppType, InstalledSkill, SkillApps};
    use crate::database::Database;
    #[cfg(unix)]
    use crate::error::AppError;
    use crate::provider::Provider;
    use crate::services::skill::{SkillService, SyncMethod};
    use crate::services::sync_protocol::{apply_snapshot, unmanaged_top_level_entries};
    use crate::settings::{update_settings, AppSettings};
    use serial_test::serial;
    use std::collections::{BTreeSet, HashSet};
    use std::ffi::OsString;
    use std::fs;
    use std::io::{Cursor, Write};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use tempfile::{tempdir, TempDir};

    /// Points the skills SSOT at `$CC_SWITCH_TEST_HOME/.cc-switch/skills` for the
    /// guard's lifetime and restores the previous test home on drop.
    struct TestHome {
        _home: TempDir,
        previous: Option<OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let home = tempdir().expect("tempdir");
            let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
            update_settings(AppSettings::default()).expect("reset settings");
            Self {
                _home: home,
                previous,
            }
        }

        fn ssot(&self) -> PathBuf {
            SkillService::get_ssot_dir().expect("resolve skills ssot")
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn write_file(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().expect("parent dir")).expect("create parent dir");
        fs::write(path, content).expect("write file");
    }

    fn read_file(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    }

    #[cfg(unix)]
    fn zip_ssot_bytes(out_dir: &Path, name: &str) -> Vec<u8> {
        let dest = out_dir.join(name);
        super::zip_skills_ssot(&dest).expect("zip skills ssot");
        fs::read(&dest).expect("read skills zip")
    }

    #[cfg(unix)]
    fn zip_entry_names(bytes: &[u8]) -> BTreeSet<String> {
        let archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("parse skills zip");
        archive.file_names().map(str::to_string).collect()
    }

    fn string_set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    /// Builds archive bytes directly, independent of the live SSOT.
    fn zip_from_entries(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in entries {
            writer.start_file(*name, options).expect("start zip entry");
            writer
                .write_all(content.as_bytes())
                .expect("write zip entry");
        }
        writer.finish().expect("finish zip").into_inner()
    }

    fn top_level_names(dir: &Path) -> BTreeSet<String> {
        fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    /// The `keep_local` set apply_snapshot computes when the local DB manages `managed`.
    fn keep_unmanaged(managed: &[&str]) -> HashSet<String> {
        let managed: HashSet<String> = managed.iter().map(|s| s.to_string()).collect();
        unmanaged_top_level_entries(&ssot_top_level_names().expect("list ssot"), &managed)
    }

    fn installed_skill(directory: &str) -> InstalledSkill {
        InstalledSkill {
            id: format!("local:{directory}"),
            name: directory.to_string(),
            description: None,
            directory: directory.to_string(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps::default(),
            installed_at: 0,
            content_hash: None,
            updated_at: 0,
        }
    }

    /// Sync dump of a remote DB that manages the skill folder `directory`.
    fn remote_sql_managing(directory: &str) -> String {
        let remote_db = Database::memory().expect("remote db");
        remote_db
            .save_skill(&installed_skill(directory))
            .expect("save remote skill");
        // A sync import refuses dumps without any provider or MCP data.
        let provider = Provider::with_id(
            "remote-provider".to_string(),
            "Remote Provider".to_string(),
            serde_json::json!({}),
            None,
        );
        remote_db
            .save_provider("claude", &provider)
            .expect("save remote provider");
        remote_db
            .export_sql_string_for_sync()
            .expect("export remote db")
    }

    #[cfg(unix)]
    fn assert_symlink_to(path: &Path, target: &Path) {
        let meta = fs::symlink_metadata(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            meta.file_type().is_symlink(),
            "{} must still be a symlink",
            path.display()
        );
        assert_eq!(fs::read_link(path).expect("read link"), target);
    }

    /// Replaces the test SSOT directory by a symlink to a new directory inside
    /// `outer`, as a dotfiles setup does, and returns the link target.
    #[cfg(unix)]
    fn link_ssot_to_dir(ssot: &Path, outer: &Path) -> PathBuf {
        let target = outer.join("dotfiles-skills");
        fs::create_dir_all(&target).expect("create link target");
        fs::remove_dir_all(ssot).expect("remove ssot dir");
        std::os::unix::fs::symlink(&target, ssot).expect("link ssot");
        target
    }

    /// Names of the hidden backups a download keeps of the previous SSOT in `dir`.
    fn private_backups(dir: &Path) -> Vec<String> {
        top_level_names(dir)
            .into_iter()
            .filter(|name| name.contains(".sync-bak-"))
            .collect()
    }

    #[test]
    #[serial]
    fn restore_skills_zip_keeps_unmanaged_local_entries() {
        let home = TestHome::new();
        let ssot = home.ssot();
        write_file(&ssot.join("managed-a/SKILL.md"), "managed a");
        write_file(&ssot.join("foreign-x/SKILL.md"), "foreign x");
        write_file(&ssot.join(".hidden/state"), "hidden");
        let keep = keep_unmanaged(&["managed-a"]);

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        restore_skills_zip(&archive, &keep).expect("restore skills zip");

        assert_eq!(
            top_level_names(&ssot),
            string_set(&[".hidden", "foreign-x", "managed-b"])
        );
        assert_eq!(read_file(&ssot.join("managed-b/SKILL.md")), "managed b");
        assert_eq!(read_file(&ssot.join("foreign-x/SKILL.md")), "foreign x");
        assert_eq!(read_file(&ssot.join(".hidden/state")), "hidden");
        assert!(
            !ssot.with_extension("bak").exists(),
            "the previous SSOT must be cleaned up"
        );
    }

    #[test]
    #[serial]
    fn restore_skills_zip_prefers_archive_copy_of_unmanaged_entry() {
        let home = TestHome::new();
        let ssot = home.ssot();
        write_file(&ssot.join("foreign-x/SKILL.md"), "local");
        write_file(&ssot.join("foreign-x/local-only.md"), "local");
        write_file(&ssot.join("Foreign-Y/SKILL.md"), "local");
        let keep = keep_unmanaged(&[]);

        let archive = zip_from_entries(&[
            ("foreign-x/SKILL.md", "remote"),
            ("foreign-y/SKILL.md", "remote"),
        ]);
        restore_skills_zip(&archive, &keep).expect("restore skills zip");

        assert_eq!(
            top_level_names(&ssot),
            string_set(&["foreign-x", "foreign-y"]),
            "a local entry is only kept when the archive has no entry of that name in any case"
        );
        assert_eq!(read_file(&ssot.join("foreign-x/SKILL.md")), "remote");
        assert_eq!(read_file(&ssot.join("foreign-y/SKILL.md")), "remote");
        assert!(!ssot.join("foreign-x/local-only.md").exists());
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn restore_skills_zip_keeps_preserved_symlink_as_symlink() {
        use std::os::unix::fs::symlink;

        let home = TestHome::new();
        let ssot = home.ssot();
        let target = tempdir().expect("link target");
        write_file(&target.path().join("SKILL.md"), "linked");
        symlink(target.path(), ssot.join("linked-skill")).expect("top-level link");
        let keep = keep_unmanaged(&[]);

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        restore_skills_zip(&archive, &keep).expect("restore skills zip");

        let meta = fs::symlink_metadata(ssot.join("linked-skill")).expect("preserved link");
        assert!(meta.file_type().is_symlink(), "must still be a symlink");
        assert_eq!(read_file(&ssot.join("linked-skill/SKILL.md")), "linked");
    }

    #[test]
    #[serial]
    fn apply_snapshot_mirrors_managed_skills_and_keeps_foreign_ones() {
        let home = TestHome::new();
        let ssot = home.ssot();
        write_file(&ssot.join("managed-a/SKILL.md"), "managed a");
        write_file(&ssot.join("foreign-x/SKILL.md"), "foreign x");

        let local_db = Database::memory().expect("local db");
        local_db
            .save_skill(&installed_skill("managed-a"))
            .expect("save local skill");
        let remote_sql = remote_sql_managing("managed-b");

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        apply_snapshot(&local_db, remote_sql.as_bytes(), &archive).expect("apply snapshot");

        assert_eq!(
            top_level_names(&ssot),
            string_set(&["foreign-x", "managed-b"])
        );
        assert_eq!(read_file(&ssot.join("foreign-x/SKILL.md")), "foreign x");
    }

    #[test]
    #[serial]
    fn apply_snapshot_db_failure_restores_previous_ssot() {
        let home = TestHome::new();
        let ssot = home.ssot();
        write_file(&ssot.join("managed-a/SKILL.md"), "managed a");
        write_file(&ssot.join("foreign-x/SKILL.md"), "foreign x");
        let db = Database::memory().expect("db");
        db.save_skill(&installed_skill("managed-a"))
            .expect("save local skill");

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        apply_snapshot(&db, b"-- not a CC Switch export", &archive)
            .expect_err("an invalid database dump must fail the import");

        assert_eq!(
            top_level_names(&ssot),
            string_set(&["foreign-x", "managed-a"])
        );
        assert_eq!(read_file(&ssot.join("managed-a/SKILL.md")), "managed a");
        assert_eq!(read_file(&ssot.join("foreign-x/SKILL.md")), "foreign x");
    }

    /// SSOT `foo` with prompt v1, enabled locally for Claude and Codex.
    fn seed_foo_enabled_for_codex(ssot: &Path) -> Arc<Database> {
        write_file(&ssot.join("foo/SKILL.md"), "foo");
        write_file(&ssot.join("foo/prompt.md"), "v1");
        let db = Arc::new(Database::memory().expect("local db"));
        let mut skill = installed_skill("foo");
        skill.apps = SkillApps {
            claude: true,
            codex: true,
            ..Default::default()
        };
        db.save_skill(&skill).expect("save local skill");
        db
    }

    /// Downloads a snapshot from a device where `foo` was updated to v2 and
    /// is no longer enabled for any app, then runs the post-download Codex sync.
    fn download_foo_v2_disabled_and_sync_codex(db: &Arc<Database>) {
        let archive = zip_from_entries(&[("foo/SKILL.md", "foo"), ("foo/prompt.md", "v2")]);
        apply_snapshot(db, remote_sql_managing("foo").as_bytes(), &archive)
            .expect("apply snapshot");
        SkillService::sync_to_app(db, &AppType::Codex).expect("post-download codex sync");
    }

    fn codex_foo() -> PathBuf {
        SkillService::get_app_skills_dir(&AppType::Codex)
            .expect("codex skills dir")
            .join("foo")
    }

    #[test]
    #[serial]
    fn download_removes_copy_of_skill_disabled_on_other_device() {
        let home = TestHome::new();
        update_settings(AppSettings {
            skill_sync_method: SyncMethod::Copy,
            ..AppSettings::default()
        })
        .expect("switch to copy sync");
        let db = seed_foo_enabled_for_codex(&home.ssot());
        SkillService::sync_to_app(&db, &AppType::Codex).expect("copy foo into codex");
        assert_eq!(read_file(&codex_foo().join("prompt.md")), "v1");

        download_foo_v2_disabled_and_sync_codex(&db);

        assert!(
            fs::symlink_metadata(codex_foo()).is_err(),
            "the stale v1 copy must not keep a skill disabled on another device loaded"
        );
        assert_eq!(read_file(&home.ssot().join("foo/prompt.md")), "v2");
    }

    #[test]
    #[serial]
    fn download_removes_unmarked_legacy_copy_of_skill_disabled_on_other_device() {
        let home = TestHome::new();
        let db = seed_foo_enabled_for_codex(&home.ssot());
        // A copy made before copies carried an ownership marker.
        write_file(&codex_foo().join("SKILL.md"), "foo");
        write_file(&codex_foo().join("prompt.md"), "v1");

        download_foo_v2_disabled_and_sync_codex(&db);

        assert!(
            fs::symlink_metadata(codex_foo()).is_err(),
            "a legacy copy identical to the pre-download SSOT is CC Switch's and must be removed"
        );
    }

    #[test]
    #[serial]
    fn download_keeps_edited_copy_of_skill_disabled_on_other_device() {
        let home = TestHome::new();
        let db = seed_foo_enabled_for_codex(&home.ssot());
        write_file(&codex_foo().join("SKILL.md"), "foo");
        write_file(&codex_foo().join("prompt.md"), "v1 edited by the user");

        download_foo_v2_disabled_and_sync_codex(&db);

        assert_eq!(
            read_file(&codex_foo().join("prompt.md")),
            "v1 edited by the user",
            "a copy CC Switch cannot prove it placed must be kept"
        );
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn apply_snapshot_succeeds_with_dangling_symlink_in_ssot() {
        use std::os::unix::fs::symlink;

        let home = TestHome::new();
        let ssot = home.ssot();
        write_file(&ssot.join("skill-a/SKILL.md"), "a");
        symlink("missing.md", ssot.join("skill-a/dangling.md")).expect("dangling link");
        let local_db = Database::memory().expect("local db");

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        apply_snapshot(
            &local_db,
            remote_sql_managing("managed-b").as_bytes(),
            &archive,
        )
        .expect("a dangling link in the SSOT must not block a download");

        assert_eq!(read_file(&ssot.join("managed-b/SKILL.md")), "managed b");
        assert_eq!(read_file(&ssot.join("skill-a/SKILL.md")), "a");
        assert_symlink_to(&ssot.join("skill-a/dangling.md"), Path::new("missing.md"));
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn apply_snapshot_db_failure_keeps_symlinks_as_symlinks() {
        use std::os::unix::fs::symlink;

        let home = TestHome::new();
        let ssot = home.ssot();
        let target = tempdir().expect("link target");
        write_file(&target.path().join("SKILL.md"), "linked");
        write_file(&ssot.join("skill-a/SKILL.md"), "a");
        symlink(target.path(), ssot.join("linked-skill")).expect("top-level link");
        symlink("missing.md", ssot.join("skill-a/dangling.md")).expect("dangling link");
        let db = Database::memory().expect("db");

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        let err = apply_snapshot(&db, b"-- not a CC Switch export", &archive)
            .expect_err("an invalid database dump must fail the import");
        assert!(
            matches!(&err, AppError::Localized { key, .. } if *key == "backup.sql.invalid_format"),
            "the import, not the skills backup, must fail: {err:?}"
        );

        assert_eq!(
            top_level_names(&ssot),
            string_set(&["linked-skill", "skill-a"])
        );
        assert_symlink_to(&ssot.join("linked-skill"), target.path());
        assert_eq!(read_file(&ssot.join("linked-skill/SKILL.md")), "linked");
        assert_symlink_to(&ssot.join("skill-a/dangling.md"), Path::new("missing.md"));
        assert_eq!(read_file(&ssot.join("skill-a/SKILL.md")), "a");
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn restore_skills_zip_through_symlinked_ssot_keeps_link_and_unmanaged_entries() {
        let home = TestHome::new();
        let ssot = home.ssot();
        let outer = tempdir().expect("dotfiles dir");
        let target = link_ssot_to_dir(&ssot, outer.path());
        write_file(&target.join("managed-a/SKILL.md"), "managed a");
        write_file(&target.join("foreign-x/SKILL.md"), "foreign x");
        let keep = keep_unmanaged(&["managed-a"]);

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        restore_skills_zip(&archive, &keep).expect("restore skills zip");

        assert_symlink_to(&ssot, &target);
        assert_eq!(
            top_level_names(&target),
            string_set(&["foreign-x", "managed-b"])
        );
        assert_eq!(read_file(&target.join("managed-b/SKILL.md")), "managed b");
        assert_eq!(read_file(&target.join("foreign-x/SKILL.md")), "foreign x");
        assert_eq!(
            top_level_names(outer.path()),
            string_set(&["dotfiles-skills"]),
            "no backup of the link target may remain"
        );
        assert!(private_backups(ssot.parent().expect("ssot parent")).is_empty());
    }

    #[test]
    #[serial]
    fn restore_skills_zip_leaves_existing_bak_dir_alone() {
        let home = TestHome::new();
        let ssot = home.ssot();
        write_file(&ssot.join("managed-a/SKILL.md"), "managed a");
        let user_bak = ssot.with_extension("bak");
        write_file(&user_bak.join("marker"), "user data");

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        restore_skills_zip(&archive, &keep_unmanaged(&["managed-a"])).expect("restore skills zip");

        assert_eq!(top_level_names(&ssot), string_set(&["managed-b"]));
        assert_eq!(
            read_file(&user_bak.join("marker")),
            "user data",
            "a directory the user named skills.bak must survive a download"
        );
    }

    #[test]
    #[serial]
    fn restore_skills_zip_leaves_no_private_backup() {
        let home = TestHome::new();
        let ssot = home.ssot();
        let parent = ssot.parent().expect("ssot parent").to_path_buf();
        write_file(&ssot.join("foreign-x/SKILL.md"), "foreign x");

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        restore_skills_zip(&archive, &keep_unmanaged(&[])).expect("restore skills zip");
        assert!(private_backups(&parent).is_empty());

        restore_skills_zip(b"not a zip archive", &keep_unmanaged(&[]))
            .expect_err("a corrupt archive must fail the restore");
        assert!(private_backups(&parent).is_empty());
        assert_eq!(
            top_level_names(&ssot),
            string_set(&["foreign-x", "managed-b"])
        );
    }

    #[cfg(unix)]
    #[test]
    fn replace_ssot_root_failure_restores_previous_root_without_backup() {
        let temp = tempdir().expect("tempdir");
        let root = temp.path().join("skills");
        write_file(&root.join("skill-a/SKILL.md"), "a");
        // Short names: a socket path must fit in sun_path (104-108 bytes) even
        // under a long TMPDIR.
        let extracted = temp.path().join("x");
        write_file(&extracted.join("b/SKILL.md"), "b");
        // Opening a socket fails (ENXIO) even as root, so copying the tree fails midway.
        let _socket =
            std::os::unix::net::UnixListener::bind(extracted.join("b/s")).expect("bind socket");

        replace_ssot_root(&extracted, &root, &HashSet::new())
            .expect_err("copying a socket must fail the restore");

        assert_eq!(top_level_names(&root), string_set(&["skill-a"]));
        assert_eq!(read_file(&root.join("skill-a/SKILL.md")), "a");
        assert_eq!(
            top_level_names(temp.path()),
            string_set(&["skills", "x"]),
            "the previous root must be moved back, leaving no backup"
        );
    }

    #[cfg(unix)]
    #[test]
    fn resolve_ssot_root_rejects_dangling_link_without_touching_it() {
        let temp = tempdir().expect("tempdir");
        let link = temp.path().join("skills");
        std::os::unix::fs::symlink(temp.path().join("missing"), &link).expect("dangling link");

        let err = resolve_ssot_root(&link).expect_err("a dangling SSOT link must be rejected");
        assert!(
            matches!(&err, AppError::Localized { key, .. } if *key == "webdav.sync.skills_ssot_dangling_link"),
            "unexpected error: {err:?}"
        );
        assert_symlink_to(&link, &temp.path().join("missing"));
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn apply_snapshot_db_failure_keeps_symlinked_ssot() {
        let home = TestHome::new();
        let ssot = home.ssot();
        let outer = tempdir().expect("dotfiles dir");
        let target = link_ssot_to_dir(&ssot, outer.path());
        write_file(&target.join("managed-a/SKILL.md"), "managed a");
        write_file(&target.join("foreign-x/SKILL.md"), "foreign x");
        let db = Database::memory().expect("db");
        db.save_skill(&installed_skill("managed-a"))
            .expect("save local skill");

        let archive = zip_from_entries(&[("managed-b/SKILL.md", "managed b")]);
        let err = apply_snapshot(&db, b"-- not a CC Switch export", &archive)
            .expect_err("an invalid database dump must fail the import");
        assert!(
            matches!(&err, AppError::Localized { key, .. } if *key == "backup.sql.invalid_format"),
            "the import, not the skills swap, must fail: {err:?}"
        );

        assert_symlink_to(&ssot, &target);
        assert_eq!(
            top_level_names(&target),
            string_set(&["foreign-x", "managed-a"])
        );
        assert_eq!(read_file(&target.join("managed-a/SKILL.md")), "managed a");
        assert_eq!(read_file(&target.join("foreign-x/SKILL.md")), "foreign x");
        assert_eq!(
            top_level_names(outer.path()),
            string_set(&["dotfiles-skills"])
        );
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn zip_skills_ssot_stores_symlinks_under_their_own_path() {
        use std::os::unix::fs::symlink;

        let home = TestHome::new();
        let ssot = home.ssot();
        write_file(&ssot.join("skill-a/AGENTS.md"), "agents");
        write_file(&ssot.join("skill-b/LICENSE"), "license");
        write_file(&ssot.join("skill-b/shared/x"), "shared");
        symlink("AGENTS.md", ssot.join("skill-a/CLAUDE.md")).expect("in-skill file link");
        symlink("../skill-b/LICENSE", ssot.join("skill-a/LICENSE")).expect("cross-skill link");
        symlink("../skill-b/shared", ssot.join("skill-a/shared")).expect("dir link");

        let out = tempdir().expect("tempdir");
        let first = zip_ssot_bytes(out.path(), "first.zip");
        let second = zip_ssot_bytes(out.path(), "second.zip");
        assert_eq!(first, second, "zipping the same SSOT must be deterministic");

        assert_eq!(
            zip_entry_names(&first),
            string_set(&[
                "skill-a/",
                "skill-a/AGENTS.md",
                "skill-a/CLAUDE.md",
                "skill-a/LICENSE",
                "skill-a/shared/",
                "skill-a/shared/x",
                "skill-b/",
                "skill-b/LICENSE",
                "skill-b/shared/",
                "skill-b/shared/x",
            ])
        );

        restore_skills_zip(&first, &HashSet::new()).expect("restore skills zip");
        for (rel, content) in [
            ("skill-a/AGENTS.md", "agents"),
            ("skill-a/CLAUDE.md", "agents"),
            ("skill-a/LICENSE", "license"),
            ("skill-a/shared/x", "shared"),
            ("skill-b/LICENSE", "license"),
            ("skill-b/shared/x", "shared"),
        ] {
            let path = ssot.join(rel);
            let meta = fs::symlink_metadata(&path).unwrap_or_else(|e| panic!("{rel}: {e}"));
            assert!(meta.file_type().is_file(), "{rel} must be a regular file");
            assert_eq!(fs::read_to_string(&path).expect("read"), content, "{rel}");
        }
        let shared = fs::symlink_metadata(ssot.join("skill-a/shared")).expect("skill-a/shared");
        assert!(
            shared.file_type().is_dir(),
            "skill-a/shared must be a real dir"
        );
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn zip_skills_ssot_skips_cycles_dangling_and_outside_symlinks() {
        use std::os::unix::fs::symlink;

        let home = TestHome::new();
        let ssot = home.ssot();
        let outside = tempdir().expect("outside dir");
        write_file(&outside.path().join("secret"), "outside");
        write_file(&ssot.join("skill-a/SKILL.md"), "a");
        symlink("..", ssot.join("skill-a/loop")).expect("cycle link");
        symlink(".", ssot.join("skill-a/self")).expect("self link");
        symlink("missing.md", ssot.join("skill-a/dangling.md")).expect("dangling link");
        symlink(outside.path(), ssot.join("skill-a/outside")).expect("outside link");

        let out = tempdir().expect("tempdir");
        let bytes = zip_ssot_bytes(out.path(), "skills.zip");
        assert_eq!(
            zip_entry_names(&bytes),
            string_set(&["skill-a/", "skill-a/SKILL.md"])
        );
    }

    #[test]
    fn zip_dirs_to_file_skips_dot_entries_and_leaves_no_temp_on_error() {
        let src = tempdir().expect("source dir");
        let skill = src.path().join("skill-a");
        write_file(&skill.join("SKILL.md"), "a");
        write_file(&skill.join("docs/guide.md"), "guide");
        write_file(&skill.join(".hidden"), "hidden");
        write_file(&skill.join(".git/config"), "git");

        let out = tempdir().expect("output dir");
        let dest = out.path().join("export.zip");
        super::zip_dirs_to_file(&[("renamed".to_string(), skill.clone())], &dest)
            .expect("zip dirs");
        let bytes = fs::read(&dest).expect("read export zip");
        let names: BTreeSet<String> = zip::ZipArchive::new(Cursor::new(bytes))
            .expect("parse export zip")
            .file_names()
            .map(str::to_string)
            .collect();
        assert_eq!(
            names,
            string_set(&[
                "renamed/",
                "renamed/SKILL.md",
                "renamed/docs/",
                "renamed/docs/guide.md"
            ])
        );
        assert_eq!(top_level_names(out.path()), string_set(&["export.zip"]));

        let missing_parent = out.path().join("missing").join("export.zip");
        super::zip_dirs_to_file(&[("skill-a".to_string(), skill.clone())], &missing_parent)
            .expect_err("a destination in a missing directory must fail");

        let failed = out.path().join("failed.zip");
        super::zip_dirs_to_file(
            &[
                ("skill-a".to_string(), skill),
                ("gone".to_string(), src.path().join("gone")),
            ],
            &failed,
        )
        .expect_err("a missing source directory must fail the export");
        assert_eq!(
            top_level_names(out.path()),
            string_set(&["export.zip"]),
            "a failed export must leave neither the destination nor a temporary file"
        );
    }

    #[cfg(unix)]
    #[test]
    fn zip_dirs_to_file_follows_linked_skill_dirs_and_inner_links() {
        use std::os::unix::fs::symlink;

        let outside = tempdir().expect("link target");
        write_file(&outside.path().join("SKILL.md"), "linked");
        write_file(&outside.path().join("AGENTS.md"), "agents");
        symlink("AGENTS.md", outside.path().join("CLAUDE.md")).expect("inner link");
        let ssot = tempdir().expect("ssot");
        let entry = ssot.path().join("linked-skill");
        symlink(outside.path(), &entry).expect("skill dir link");

        let out = tempdir().expect("output dir");
        let dest = out.path().join("export.zip");
        super::zip_dirs_to_file(&[("linked-skill".to_string(), entry)], &dest).expect("zip dirs");

        let mut archive =
            zip::ZipArchive::new(fs::File::open(&dest).expect("open export")).expect("parse");
        let names: BTreeSet<String> = archive.file_names().map(str::to_string).collect();
        assert_eq!(
            names,
            string_set(&[
                "linked-skill/",
                "linked-skill/AGENTS.md",
                "linked-skill/CLAUDE.md",
                "linked-skill/SKILL.md"
            ])
        );
        let mut content = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name("linked-skill/CLAUDE.md").expect("entry"),
            &mut content,
        )
        .expect("read entry");
        assert_eq!(content, "agents");
    }

    #[test]
    fn mark_visited_dir_tracks_canonical_duplicates() {
        let temp = tempdir().expect("tempdir");
        let dir = temp.path().join("skills");
        std::fs::create_dir_all(&dir).expect("create dir");

        let mut visited = HashSet::new();
        assert!(mark_visited_dir(&dir, &mut visited).expect("first visit"));
        assert!(!mark_visited_dir(&dir, &mut visited).expect("second visit"));
    }

    #[test]
    fn copy_entry_with_total_limit_rejects_oversized_stream_before_write() {
        let mut reader = Cursor::new(vec![1u8; 16]);
        let mut writer = Vec::new();
        let mut total_bytes = 0u64;

        let err = copy_entry_with_total_limit(
            &mut reader,
            &mut writer,
            &mut total_bytes,
            8,
            Path::new("skills-extracted/file.bin"),
        )
        .expect_err("stream larger than limit should be rejected");
        assert!(
            err.to_string().contains("too large") || err.to_string().contains("超过"),
            "unexpected error: {err}"
        );
        assert_eq!(
            writer.len(),
            0,
            "should not write when the first chunk exceeds limit"
        );
    }
}
