//! The skills artifact of a sync snapshot (`skills.zip`).
//!
//! Only the skill directories CC Switch manages (the rows of the skills
//! table) are packed, replaced or removed: with Unified storage the skills
//! root is `~/.agents/skills`, which other agent tools share, and their
//! directories stay as they are on every device (CCS-207). A restore stages
//! each incoming directory inside the root, swaps directories one by one and
//! imports the database last, undoing every swap if the import fails. A crash
//! part-way leaves each directory either its old or its new version, next to
//! set-aside copies that the startup sweep ([`ssot::sweep_leftovers`]) puts
//! back or deletes.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use tempfile::{tempdir, TempDir};
use zip::write::SimpleFileOptions;
use zip::DateTime;

use crate::database::Database;
use crate::error::AppError;
use crate::services::skill::{ssot, SkillService};

use crate::services::sync_protocol::{
    io_context_localized, localized, MAX_SYNC_ARTIFACT_BYTES, REMOTE_SKILLS_ZIP,
};

/// Maximum number of entries allowed in a zip archive.
const MAX_EXTRACT_ENTRIES: usize = 10_000;

/// A snapshot's `skills.zip`, unpacked into a temporary directory.
pub(crate) struct ExtractedSkills {
    _tmp: TempDir,
    dir: PathBuf,
}

fn ssot_root() -> Result<PathBuf, AppError> {
    SkillService::get_ssot_dir().map_err(|e| {
        localized(
            "webdav.sync.skills_ssot_dir_failed",
            format!("获取 Skills SSOT 目录失败: {e}"),
            format!("Failed to resolve Skills SSOT directory: {e}"),
        )
    })
}

/// Whether a skill row's `directory` names one entry directly under the
/// skills root. Rows that do not are never packed, restored or removed;
/// hidden names are swap leftovers, not skills.
pub(crate) fn is_skill_dir_name(name: &str) -> bool {
    !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && matches!(
            Path::new(name).components().collect::<Vec<_>>().as_slice(),
            [Component::Normal(_)]
        )
}

/// The skill directories `db` manages.
pub(crate) fn managed_skill_dirs(db: &Database) -> Result<BTreeSet<String>, AppError> {
    Ok(db
        .get_all_installed_skills()?
        .into_values()
        .map(|skill| skill.directory)
        .filter(|dir| is_skill_dir_name(dir))
        .collect())
}

/// The skill directories a snapshot's database export manages.
pub(crate) fn snapshot_skill_dirs(sql: &str) -> Result<BTreeSet<String>, AppError> {
    Ok(Database::skill_directories_in_sync_export(sql)?
        .into_iter()
        .filter(|dir| is_skill_dir_name(dir))
        .collect())
}

/// Pack the `managed` skill directories of the skills root into `dest_path`
/// (deterministic: sorted entries, fixed timestamps). Other entries of the
/// root are not packed: with Unified storage they are other tools' skills.
pub(crate) fn zip_skills_ssot(
    dest_path: &Path,
    managed: &BTreeSet<String>,
) -> Result<(), AppError> {
    let source = ssot_root()?;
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
        let mut visited = HashSet::new();
        mark_visited_dir(&canonical_root, &mut visited)?;
        for name in managed {
            let path = canonical_root.join(name);
            if path.is_dir() {
                zip_entry(&canonical_root, &path, &mut writer, options, &mut visited)?;
            }
        }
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

pub(crate) fn extract_skills_zip(raw: &[u8]) -> Result<ExtractedSkills, AppError> {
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

    Ok(ExtractedSkills {
        _tmp: tmp,
        dir: extracted,
    })
}

/// Restore a snapshot's skills into the skills root, then run `import` (the
/// database import). The caller holds the skill mutation lock.
///
/// - Each directory of `snapshot_skills` that `extracted` has replaces the
///   local one; one it lacks keeps the local one. A replaced directory that
///   no local row owns (with Unified storage, another tool's or the user's
///   skill of the same name) is first copied to skill-backups, as an install
///   does, unless it already holds the incoming content.
/// - Each directory of `local_skills` that `snapshot_skills` lacks is removed.
/// - Every other entry of the root stays as it is: with Unified storage it can
///   be another tool's skill. An archived directory that no snapshot row names
///   (older clients packed the whole root) is not restored.
///
/// Every incoming directory is staged, and every unmanaged directory backed
/// up, before the first swap. If a swap or `import` fails, every swap is
/// undone; the replaced and removed directories are deleted only once
/// `import` has succeeded.
pub(crate) fn restore_managed_skills<T>(
    extracted: &ExtractedSkills,
    snapshot_skills: &BTreeSet<String>,
    local_skills: &BTreeSet<String>,
    import: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let root = ssot_root()?;
    let mut staged = Vec::new();
    for name in snapshot_skills {
        let source = extracted.dir.join(name);
        if source.is_dir() {
            let dir = ssot::stage(&source, &root, name).map_err(|e| {
                localized(
                    "webdav.sync.skills_stage_failed",
                    format!("暂存 Skill {name} 失败: {e:#}"),
                    format!("Failed to stage skill {name}: {e:#}"),
                )
            })?;
            staged.push((name, dir));
        }
    }
    for (name, _) in &staged {
        back_up_unmanaged(&root, &extracted.dir.join(name), name, local_skills)?;
    }
    // Compared without case: on macOS and Windows `Foo` and `foo` are one
    // directory, which the snapshot's `Foo` has just replaced.
    let mut removed = local_skills.iter().filter(|local| {
        !snapshot_skills
            .iter()
            .any(|name| name.eq_ignore_ascii_case(local))
    });

    let mut swaps = SkillSwaps {
        root,
        done: Vec::new(),
    };
    let swapped = staged
        .into_iter()
        .try_for_each(|(name, dir)| swaps.replace(name, dir))
        .and_then(|()| removed.try_for_each(|name| swaps.remove(name)));
    if let Err(err) = swapped {
        return Err(match swaps.roll_back() {
            Ok(()) => err,
            Err(rollback_err) => localized(
                "sync.skills_restore_and_rollback_failed",
                format!("恢复 Skills 失败: {err}; 同时回滚 Skills 失败: {rollback_err}"),
                format!(
                    "Restoring skills failed: {err}; skills rollback also failed: {rollback_err}"
                ),
            ),
        });
    }

    #[cfg(test)]
    crash::point();
    match import() {
        Ok(value) => {
            swaps.finish();
            Ok(value)
        }
        Err(db_err) => Err(match swaps.roll_back() {
            Ok(()) => db_err,
            Err(rollback_err) => localized(
                "sync.db_import_and_rollback_failed",
                format!("导入数据库失败: {db_err}; 同时回滚 Skills 失败: {rollback_err}"),
                format!(
                    "Database import failed: {db_err}; skills rollback also failed: {rollback_err}"
                ),
            ),
        }),
    }
}

/// Copy `<root>/<name>` to skill-backups when it exists, no row of
/// `local_skills` names it and it differs from `incoming`, the copy that is
/// about to replace it.
fn back_up_unmanaged(
    root: &Path,
    incoming: &Path,
    name: &str,
    local_skills: &BTreeSet<String>,
) -> Result<(), AppError> {
    let dest = root.join(name);
    if local_skills.contains(name) || !exists_or_link(&dest) {
        return Ok(());
    }
    if let (Ok(existing), Ok(new)) = (
        SkillService::compute_dir_hash(&dest),
        SkillService::compute_dir_hash(incoming),
    ) {
        if existing == new {
            return Ok(());
        }
    }
    let backup = SkillService::back_up_displaced_dir(&dest, name).map_err(|e| {
        localized(
            "webdav.sync.skills_backup_failed",
            format!("备份未受 CC Switch 管理的 Skill 目录 {name} 失败: {e:#}"),
            format!("Failed to back up the skill directory {name}, which CC Switch does not manage: {e:#}"),
        )
    })?;
    log::info!(
        "[Sync] {} is not a skill CC Switch manages; backed it up to {} before replacing it",
        dest.display(),
        backup.display()
    );
    Ok(())
}

/// The directory swaps of one restore.
struct SkillSwaps {
    root: PathBuf,
    done: Vec<Swapped>,
}

/// A swapped directory: `name` under the root now holds the snapshot's copy
/// (`replaced`) or nothing, and `previous` is the local copy, set aside.
struct Swapped {
    name: String,
    previous: Option<PathBuf>,
    replaced: bool,
}

impl SkillSwaps {
    /// Move `<root>/<name>`, if any, to a set-aside name.
    fn set_aside(&self, name: &str) -> Result<Option<PathBuf>, AppError> {
        let dest = self.root.join(name);
        if !exists_or_link(&dest) {
            return Ok(None);
        }
        // Named like `ssot::commit`'s set-aside copies, so that the startup
        // sweep puts a stranded copy back under its exact name.
        let aside = ssot::aside_path(&self.root, name);
        #[cfg(test)]
        crash::point();
        fs::rename(&dest, &aside).map_err(|e| AppError::io(&dest, e))?;
        Ok(Some(aside))
    }

    fn replace(&mut self, name: &str, staged: ssot::StagedDir) -> Result<(), AppError> {
        let previous = self.set_aside(name)?;
        let dest = self.root.join(name);
        #[cfg(test)]
        crash::point();
        // `dest` is free: `commit` only renames the staged copy in.
        if let Err(e) = ssot::commit(staged, &dest, || Ok(())) {
            if let Some(previous) = &previous {
                if let Err(e) = fs::rename(previous, &dest) {
                    log::error!(
                        "[Sync] Failed to put {} back from {}: {e}",
                        dest.display(),
                        previous.display()
                    );
                }
            }
            return Err(localized(
                "webdav.sync.skills_swap_failed",
                format!("替换 Skill {name} 失败: {e:#}"),
                format!("Failed to replace skill {name}: {e:#}"),
            ));
        }
        self.done.push(Swapped {
            name: name.to_string(),
            previous,
            replaced: true,
        });
        Ok(())
    }

    fn remove(&mut self, name: &str) -> Result<(), AppError> {
        if let Some(previous) = self.set_aside(name)? {
            self.done.push(Swapped {
                name: name.to_string(),
                previous: Some(previous),
                replaced: false,
            });
        }
        Ok(())
    }

    /// Undo every swap, newest first.
    fn roll_back(self) -> Result<(), String> {
        let mut failures = Vec::new();
        for swapped in self.done.into_iter().rev() {
            let dest = self.root.join(&swapped.name);
            let undone = if swapped.replaced {
                put_back(
                    &self.root,
                    &swapped.name,
                    swapped.previous.as_deref(),
                    &dest,
                )
            } else {
                match &swapped.previous {
                    Some(previous) => fs::rename(previous, &dest),
                    None => Ok(()),
                }
            };
            if let Err(e) = undone {
                failures.push(format!("{}: {e}", dest.display()));
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }

    /// Delete the set-aside local copies once the import has succeeded. Each
    /// is first renamed to a staging name, which the startup sweep deletes
    /// instead of putting it back, so that a crash or a failed delete here
    /// cannot bring back a skill the imported database dropped. A crash
    /// between the import and these renames still can (the copy is then an
    /// unmanaged directory again); that window is a few renames long.
    fn finish(self) {
        let root = self.root;
        let discards: Vec<PathBuf> = self
            .done
            .into_iter()
            .filter_map(|swapped| {
                let previous = swapped.previous?;
                let discard = ssot::staging_path(&root, &swapped.name);
                match fs::rename(&previous, &discard) {
                    Ok(()) => Some(discard),
                    Err(e) => {
                        log::warn!("[Sync] Failed to rename {}: {e}", previous.display());
                        Some(previous)
                    }
                }
            })
            .collect();
        #[cfg(test)]
        crash::point();
        for discard in discards {
            if let Err(e) = remove_any(&discard) {
                log::warn!(
                    "[Sync] Failed to remove replaced skill dir {}: {e}",
                    discard.display()
                );
            }
        }
    }
}

/// Replace `dest` with `previous` (or nothing). `dest` is first renamed to a
/// staging name, which the startup sweep deletes if removing it here fails.
fn put_back(root: &Path, name: &str, previous: Option<&Path>, dest: &Path) -> std::io::Result<()> {
    let discard = ssot::staging_path(root, name);
    fs::rename(dest, &discard)?;
    if let Some(previous) = previous {
        if let Err(e) = fs::rename(previous, dest) {
            let _ = fs::rename(&discard, dest);
            return Err(e);
        }
    }
    if let Err(e) = remove_any(&discard) {
        log::warn!("[Sync] Failed to remove {}: {e}", discard.display());
    }
    Ok(())
}

fn exists_or_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn remove_any(path: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        #[cfg(windows)]
        if fs::remove_dir(path).is_ok() {
            return Ok(());
        }
        fs::remove_file(path)
    } else if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Put back the skills a cut-short restore of an earlier version stranded in
/// `<root>.bak`. That restore renamed the whole root to `<root>.bak`, copied
/// the snapshot into a new root, deleted the backup and only then imported
/// the database: a skill the database manages but the root lacks may have its
/// only copy in the backup, and it is moved back. Nothing else is touched (a
/// `skills.bak` next to the shared Unified root may be the user's or another
/// tool's), and the backup is removed only once it is empty.
///
/// Runs at startup, before the swap sweep.
pub(crate) fn recover_interrupted_restore(db: &Database) {
    let _skills_lock = SkillService::lock_mutations();
    let root = match ssot_root() {
        Ok(root) => root,
        Err(e) => {
            log::warn!("[Sync] Cannot check for an interrupted skills restore: {e}");
            return;
        }
    };
    let backup = root.with_extension("bak");
    if !fs::symlink_metadata(&backup).is_ok_and(|meta| meta.is_dir()) {
        return;
    }
    let managed = match managed_skill_dirs(db) {
        Ok(managed) => managed,
        Err(e) => {
            log::warn!(
                "[Sync] Cannot read the skills to recover from {}: {e}",
                backup.display()
            );
            return;
        }
    };
    for name in &managed {
        let (from, dest) = (backup.join(name), root.join(name));
        if !exists_or_link(&from) {
            continue;
        }
        if exists_or_link(&dest) {
            // The root's copy may be a partial one, so neither is replaced.
            log::warn!(
                "[Sync] {} is left in {}: {} exists (it may be a partial copy of it)",
                name,
                backup.display(),
                dest.display()
            );
            continue;
        }
        match fs::rename(&from, &dest) {
            Ok(()) => log::warn!(
                "[Sync] Restored {} from {}, left there by an interrupted cloud restore",
                dest.display(),
                from.display()
            ),
            Err(e) => log::warn!(
                "[Sync] Failed to restore {} from {}: {e}",
                dest.display(),
                from.display()
            ),
        }
    }
    if fs::remove_dir(&backup).is_ok() {
        log::info!("[Sync] Removed the empty {}", backup.display());
    } else {
        log::warn!(
            "[Sync] {} is not empty, so it is kept and checked again at the next start; \
             remove it once nothing in it is needed",
            backup.display()
        );
    }
}

#[cfg(test)]
mod crash {
    //! Test-only: stop a restore at a step by panicking, as a crash would
    //! (nothing is rolled back or cleaned up). Unwinding still runs
    //! destructors, which delete the staged copies, so the skills root is first
    //! saved as the crash left it; [`restore_image`] puts that back.
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, PoisonError};

    static STEPS_LEFT: Mutex<Option<usize>> = Mutex::new(None);

    fn image_path(root: &Path) -> PathBuf {
        root.with_extension("crash-image")
    }

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap().flatten() {
            let (src, dst) = (entry.path(), to.join(entry.file_name()));
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&src, &dst);
            } else {
                fs::copy(&src, &dst).unwrap();
            }
        }
    }

    /// Put back the skills root as the last crash left it.
    pub(super) fn restore_image(root: &Path) {
        fs::remove_dir_all(root).unwrap();
        fs::rename(image_path(root), root).unwrap();
    }

    /// Crash at the step after the next `steps` steps.
    pub(super) fn after_steps(steps: usize) {
        *STEPS_LEFT.lock().unwrap_or_else(PoisonError::into_inner) = Some(steps);
    }

    /// Whether a crash was set up but not reached; clears it.
    pub(super) fn clear() -> bool {
        STEPS_LEFT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .is_some()
    }

    pub(super) fn point() {
        let mut left = STEPS_LEFT.lock().unwrap_or_else(PoisonError::into_inner);
        match *left {
            Some(0) => {
                *left = None;
                drop(left);
                let root = super::ssot_root().unwrap();
                let image = image_path(&root);
                let _ = fs::remove_dir_all(&image);
                copy_tree(&root, &image);
                panic!("simulated crash");
            }
            Some(n) => *left = Some(n - 1),
            None => {}
        }
    }
}

fn zip_dir_recursive(
    root: &Path,
    current: &Path,
    writer: &mut zip::ZipWriter<fs::File>,
    options: SimpleFileOptions,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), AppError> {
    let mut entries: Vec<_> = fs::read_dir(current)
        .map_err(|e| AppError::io(current, e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::io(current, e))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        zip_entry(root, &entry.path(), writer, options, visited)?;
    }
    Ok(())
}

fn zip_entry(
    root: &Path,
    path: &Path,
    writer: &mut zip::ZipWriter<fs::File>,
    options: SimpleFileOptions,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), AppError> {
    let name = path.file_name().unwrap_or_default();
    if name.to_string_lossy().starts_with('.') {
        return Ok(());
    }

    let real_path = match fs::canonicalize(path) {
        Ok(p) if p.starts_with(root) => p,
        Ok(_) => {
            log::warn!(
                "[WebDAV] Skipping symlink outside skills root: {}",
                path.display()
            );
            return Ok(());
        }
        Err(_) => path.to_path_buf(),
    };

    let rel = real_path
        .strip_prefix(root)
        .or_else(|_| path.strip_prefix(root))
        .map_err(|e| {
            localized(
                "webdav.sync.zip_relative_path_failed",
                format!("生成 ZIP 相对路径失败: {e}"),
                format!("Failed to build relative ZIP path: {e}"),
            )
        })?;
    let rel_str = rel.to_string_lossy().replace('\\', "/");

    if real_path.is_dir() {
        if !mark_visited_dir(&real_path, visited)? {
            log::warn!(
                "[WebDAV] Skipping already visited directory: {}",
                real_path.display()
            );
            return Ok(());
        }
        writer
            .add_directory(format!("{rel_str}/"), options)
            .map_err(|e| {
                localized(
                    "webdav.sync.zip_add_directory_failed",
                    format!("写入 ZIP 目录失败: {e}"),
                    format!("Failed to write ZIP directory entry: {e}"),
                )
            })?;
        zip_dir_recursive(root, &real_path, writer, options, visited)?;
    } else {
        writer.start_file(&rel_str, options).map_err(|e| {
            localized(
                "webdav.sync.zip_start_file_failed",
                format!("写入 ZIP 文件头失败: {e}"),
                format!("Failed to start ZIP file entry: {e}"),
            )
        })?;
        let mut file = fs::File::open(&real_path).map_err(|e| AppError::io(&real_path, e))?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)
            .map_err(|e| AppError::io(&real_path, e))?;
        writer.write_all(&buf).map_err(|e| {
            localized(
                "webdav.sync.zip_write_file_failed",
                format!("写入 ZIP 文件内容失败: {e}"),
                format!("Failed to write ZIP file content: {e}"),
            )
        })?;
    }
    Ok(())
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
    use super::*;
    use crate::app_config::{AppType, InstalledSkill, McpServer, SkillApps};
    use crate::services::skill::SkillStorageLocation;
    use crate::services::sync_protocol::{apply_snapshot, pack_local_snapshot, test_hooks};
    use crate::test_support::TestHome;
    use std::io::Cursor;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::Arc;

    fn write_skill(dir: &Path, body: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("SKILL.md"), body).unwrap();
    }

    fn read_skill(dir: &Path) -> Option<String> {
        fs::read_to_string(dir.join("SKILL.md")).ok()
    }

    fn skill_row(dir: &str) -> InstalledSkill {
        InstalledSkill {
            id: format!("owner/repo:{dir}"),
            name: dir.to_string(),
            description: None,
            directory: dir.to_string(),
            repo_owner: Some("owner".into()),
            repo_name: Some("repo".into()),
            repo_branch: Some("main".into()),
            readme_url: None,
            apps: SkillApps::only(&AppType::Claude),
            installed_at: 1,
            content_hash: None,
            updated_at: 0,
        }
    }

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (path, body) in files {
            writer
                .start_file(*path, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(body.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    /// Another device's snapshot: a database export with a skill row per
    /// `managed` directory, and `files` as its skills.zip.
    fn snapshot(managed: &[&str], files: &[(&str, &str)]) -> (Vec<u8>, Vec<u8>) {
        let remote = Database::memory().unwrap();
        // An import needs a provider or an MCP server.
        remote
            .save_mcp_server(&McpServer::imported(
                "fetch",
                serde_json::json!({ "type": "stdio", "command": "echo" }),
                &AppType::Claude,
            ))
            .unwrap();
        for dir in managed {
            remote.save_skill(&skill_row(dir)).unwrap();
        }
        let sql = remote.export_sql_string_for_sync().unwrap();
        (sql.into_bytes(), zip_of(files))
    }

    /// A test home whose skills root is the Unified `~/.agents/skills`.
    fn unified_home() -> (TestHome, PathBuf) {
        let home = TestHome::new();
        crate::settings::reload_settings().unwrap();
        crate::settings::set_skill_storage_location(SkillStorageLocation::Unified).unwrap();
        let root = SkillService::get_ssot_dir().unwrap();
        assert!(
            root.starts_with(home.path()) && root.ends_with(".agents/skills"),
            "{}",
            root.display()
        );
        (home, root)
    }

    fn hidden_entries(root: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with('.'))
            .collect();
        names.sort();
        names
    }

    fn skill_dirs(db: &Database) -> Vec<String> {
        managed_skill_dirs(db).unwrap().into_iter().collect()
    }

    fn dir_set(dirs: &[&str]) -> BTreeSet<String> {
        dirs.iter().map(|dir| dir.to_string()).collect()
    }

    #[test]
    fn only_one_visible_name_is_a_skill_directory() {
        for name in ["foo", "my-skill", "a.b", "技能"] {
            assert!(is_skill_dir_name(name), "{name}");
        }
        for name in [
            "",
            ".",
            "..",
            ".hidden",
            ".foo.old-1-2",
            "a/b",
            "a\\b",
            "/abs",
            "../x",
        ] {
            assert!(!is_skill_dir_name(name), "{name}");
        }
    }

    /// CCS-207: with Unified storage the skills root is shared with other
    /// tools. A download replaces or removes only the skills either database
    /// manages, and does not spread directories no snapshot row names.
    #[test]
    #[serial_test::serial]
    fn a_download_leaves_unmanaged_skills_in_the_unified_root_alone() {
        let (_home, root) = unified_home();
        let db = Database::memory().unwrap();
        for dir in ["shared", "dropped"] {
            db.save_skill(&skill_row(dir)).unwrap();
            write_skill(&root.join(dir), &format!("local {dir}"));
        }
        write_skill(&root.join("foo"), "another tool's foo");
        // Older clients packed their whole root, another tool's `theirs` too.
        let (sql, zip) = snapshot(
            &["shared", "added"],
            &[
                ("shared/SKILL.md", "remote shared"),
                ("added/SKILL.md", "remote added"),
                ("theirs/SKILL.md", "another device's tool"),
            ],
        );

        apply_snapshot(&db, &sql, &zip).unwrap();

        assert_eq!(
            read_skill(&root.join("foo")).as_deref(),
            Some("another tool's foo")
        );
        assert_eq!(
            read_skill(&root.join("shared")).as_deref(),
            Some("remote shared")
        );
        assert_eq!(
            read_skill(&root.join("added")).as_deref(),
            Some("remote added")
        );
        assert!(!root.join("dropped").exists());
        assert!(!root.join("theirs").exists());
        assert_eq!(hidden_entries(&root), Vec::<String>::new());
        assert_eq!(skill_dirs(&db), ["added", "shared"]);
    }

    /// CCS-207: an upload packs only the skills this device manages, not
    /// other tools' skills in the Unified root.
    #[tokio::test]
    #[serial_test::serial]
    async fn an_upload_from_the_unified_root_packs_only_managed_skills() {
        let (_home, root) = unified_home();
        let db = Arc::new(Database::memory().unwrap());
        db.save_skill(&skill_row("mine")).unwrap();
        write_skill(&root.join("mine"), "mine");
        fs::write(root.join("mine/notes.md"), "notes").unwrap();
        write_skill(&root.join("foo"), "another tool's foo");

        let zip = pack_local_snapshot(&db).await.unwrap().skills_zip;

        let archive = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
        let mut names: Vec<&str> = archive.file_names().collect();
        names.sort();
        assert_eq!(names, ["mine/", "mine/SKILL.md", "mine/notes.md"]);
    }

    /// A skill set aside by a cut-short restore goes back under its exact
    /// name, hyphens and non-ASCII included: the set-aside name is one the
    /// startup sweep can read (CCS-246).
    #[test]
    #[serial_test::serial]
    fn set_aside_skills_go_back_under_their_exact_names() {
        let (_home, root) = unified_home();
        let swaps = SkillSwaps {
            root: root.clone(),
            done: Vec::new(),
        };
        for name in ["my-skill", "技能"] {
            write_skill(&root.join(name), name);
            assert!(swaps.set_aside(name).unwrap().is_some());
            assert!(!root.join(name).exists());
        }

        SkillService::sweep_interrupted_swaps();

        for name in ["my-skill", "技能"] {
            assert_eq!(read_skill(&root.join(name)).as_deref(), Some(name));
        }
        assert_eq!(hidden_entries(&root), Vec::<String>::new());
    }

    /// CCS-230 follow-up: a skill install that waits for the skill lock while
    /// a snapshot is built lands in neither its ZIP nor its database export,
    /// so the two always describe the same skills.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn a_skill_install_waiting_on_the_lock_is_in_neither_half_of_the_snapshot() {
        let (_home, root) = unified_home();
        let db = Arc::new(Database::memory().unwrap());
        db.save_skill(&skill_row("mine")).unwrap();
        write_skill(&root.join("mine"), "mine");

        let (zipped_tx, zipped_rx) = std::sync::mpsc::channel::<()>();
        let (installed_tx, installed_rx) = std::sync::mpsc::channel::<()>();
        test_hooks::set_after_skills_zip(&db, move || {
            zipped_tx.send(()).unwrap();
            // Give the install a chance to run before the export.
            let _ = installed_rx.recv_timeout(std::time::Duration::from_millis(300));
        });
        let installer = {
            let (db, root) = (Arc::clone(&db), root.clone());
            std::thread::spawn(move || {
                zipped_rx.recv().unwrap();
                let _lock = SkillService::lock_mutations();
                write_skill(&root.join("added-mid-snapshot"), "late");
                db.save_skill(&skill_row("added-mid-snapshot")).unwrap();
                let _ = installed_tx.send(());
            })
        };

        let snapshot = pack_local_snapshot(&db).await.unwrap();
        installer.join().unwrap();

        let sql = String::from_utf8(snapshot.db_sql).unwrap();
        let archive = zip::ZipArchive::new(Cursor::new(snapshot.skills_zip)).unwrap();
        let zipped = archive
            .file_names()
            .any(|name| name.starts_with("added-mid-snapshot/"));
        assert!(!zipped, "the ZIP was packed before the install");
        assert!(
            !sql.contains("added-mid-snapshot"),
            "the export must match the ZIP"
        );
        assert!(sql.contains("owner/repo:mine"));
    }

    /// CCS-207 follow-up: a skill the snapshot names but this device does not
    /// manage (another tool's or the user's directory of the same name in the
    /// Unified root) is backed up before the snapshot's copy replaces it.
    #[test]
    #[serial_test::serial]
    fn a_download_backs_up_an_unmanaged_directory_it_replaces() {
        let (_home, root) = unified_home();
        let db = Database::memory().unwrap();
        write_skill(&root.join("foo"), "another tool's foo");
        write_skill(&root.join("same"), "same content");
        let (sql, zip) = snapshot(
            &["foo", "same"],
            &[
                ("foo/SKILL.md", "remote foo"),
                ("same/SKILL.md", "same content"),
            ],
        );

        apply_snapshot(&db, &sql, &zip).unwrap();

        assert_eq!(read_skill(&root.join("foo")).as_deref(), Some("remote foo"));
        assert_eq!(
            read_skill(&root.join("same")).as_deref(),
            Some("same content")
        );
        assert_eq!(skill_dirs(&db), ["foo", "same"]);
        // `same` held the incoming content already: nothing to back up.
        let backups = SkillService::list_backups().unwrap();
        assert_eq!(backups.len(), 1, "{backups:?}");
        assert_eq!(backups[0].skill.directory, "foo");
        assert_eq!(
            read_skill(&Path::new(&backups[0].backup_path).join("skill")).as_deref(),
            Some("another tool's foo")
        );
        // A kind the restore list shows (CCS-257), not an update backup.
        let meta: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(Path::new(&backups[0].backup_path).join("meta.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(meta["kind"], "uninstall");
        assert_eq!(hidden_entries(&root), Vec::<String>::new());
    }

    /// CCS-207: a restore cut short at any step leaves each skill directory
    /// its old or its new version, and the startup sweep puts back every copy
    /// that was set aside before the import and deletes every copy after it
    /// (follow-up: a skill the imported database dropped must not come back).
    /// The root is checked as the crash left it, staged copies included.
    #[test]
    #[serial_test::serial]
    fn a_restore_cut_short_at_any_step_leaves_old_or_new_skills_for_startup_to_recover() {
        let (sql, zip) = snapshot(
            &["kept", "added"],
            &[
                ("kept/SKILL.md", "new kept"),
                ("added/SKILL.md", "new added"),
            ],
        );
        let mut put_back_a_stranded_copy = false;
        let mut swept_a_staged_copy = false;
        for step in 0.. {
            assert!(step < 10, "the restore never finished");
            let (_home, root) = unified_home();
            let db = Database::memory().unwrap();
            for dir in ["kept", "dropped"] {
                db.save_skill(&skill_row(dir)).unwrap();
                write_skill(&root.join(dir), &format!("old {dir}"));
            }
            write_skill(&root.join("foo"), "another tool's foo");

            crash::after_steps(step);
            let applied = catch_unwind(AssertUnwindSafe(|| apply_snapshot(&db, &sql, &zip)));
            let finished = crash::clear();
            assert_eq!(applied.is_ok(), finished, "step {step}");
            if finished {
                applied.unwrap().unwrap();
                assert_eq!(read_skill(&root.join("kept")).as_deref(), Some("new kept"));
                assert_eq!(
                    read_skill(&root.join("added")).as_deref(),
                    Some("new added")
                );
                assert!(!root.join("dropped").exists());
                assert_eq!(skill_dirs(&db), ["added", "kept"]);
                assert_eq!(hidden_entries(&root), Vec::<String>::new());
                // Steps: swapping `added` in, setting `kept` aside and swapping
                // it in, setting `dropped` aside, the import, and deleting the
                // set-aside copies.
                assert_eq!(step, 6);
                assert!(put_back_a_stranded_copy);
                assert!(swept_a_staged_copy);
                break;
            }

            // The next start, with the root as the crash left it.
            crash::restore_image(&root);
            put_back_a_stranded_copy |= ["kept", "dropped"]
                .iter()
                .any(|dir| !root.join(dir).exists());
            // Cut short after the import with the set-aside copies renamed for
            // deletion: the sweep must delete them, not put them back.
            swept_a_staged_copy |=
                skill_dirs(&db) == ["added", "kept"] && !hidden_entries(&root).is_empty();
            SkillService::sweep_interrupted_swaps();
            assert_eq!(
                read_skill(&root.join("foo")).as_deref(),
                Some("another tool's foo")
            );
            assert_eq!(hidden_entries(&root), Vec::<String>::new(), "step {step}");
            let kept = read_skill(&root.join("kept"));
            let added = read_skill(&root.join("added"));
            let dropped = read_skill(&root.join("dropped"));
            if skill_dirs(&db) == ["added", "kept"] {
                // Cut short after the import.
                assert_eq!(kept.as_deref(), Some("new kept"), "step {step}");
                assert_eq!(added.as_deref(), Some("new added"), "step {step}");
                assert_eq!(dropped, None, "step {step}: a dropped skill came back");
            } else {
                assert_eq!(skill_dirs(&db), ["dropped", "kept"], "step {step}");
                assert!(
                    matches!(kept.as_deref(), Some("old kept" | "new kept")),
                    "step {step}: {kept:?}"
                );
                assert!(
                    matches!(added.as_deref(), None | Some("new added")),
                    "step {step}: {added:?}"
                );
                assert_eq!(dropped.as_deref(), Some("old dropped"), "step {step}");
            }
        }
    }

    /// CCS-207: when the database import fails, every swapped directory is
    /// put back and nothing is left behind.
    #[test]
    #[serial_test::serial]
    fn a_failed_import_puts_every_skill_directory_back() {
        let (_home, root) = unified_home();
        for dir in ["kept", "dropped"] {
            write_skill(&root.join(dir), &format!("old {dir}"));
        }
        write_skill(&root.join("foo"), "another tool's foo");
        let extracted = extract_skills_zip(&zip_of(&[
            ("kept/SKILL.md", "new kept"),
            ("added/SKILL.md", "new added"),
        ]))
        .unwrap();

        let err = restore_managed_skills(
            &extracted,
            &dir_set(&["kept", "added"]),
            &dir_set(&["kept", "dropped"]),
            || Err::<(), _>(AppError::Database("import failed".into())),
        )
        .expect_err("the import failed");

        assert!(err.to_string().contains("import failed"), "{err}");
        assert_eq!(read_skill(&root.join("kept")).as_deref(), Some("old kept"));
        assert_eq!(
            read_skill(&root.join("dropped")).as_deref(),
            Some("old dropped")
        );
        assert!(!root.join("added").exists());
        assert_eq!(
            read_skill(&root.join("foo")).as_deref(),
            Some("another tool's foo")
        );
        assert_eq!(hidden_entries(&root), Vec::<String>::new());
    }

    /// CCS-207: an earlier version restored by renaming the whole root to
    /// `<root>.bak` and copying the snapshot in; a crash in between left the
    /// only copy of some skills in the backup.
    #[test]
    #[serial_test::serial]
    fn recovery_moves_back_only_managed_skills_the_root_lacks() {
        let (_home, root) = unified_home();
        let backup = root.with_extension("bak");
        let db = Database::memory().unwrap();
        for dir in ["stranded", "copied"] {
            db.save_skill(&skill_row(dir)).unwrap();
            write_skill(&backup.join(dir), &format!("old {dir}"));
        }
        write_skill(&root.join("copied"), "new copied");
        // Not CC Switch's: the backup may be the user's or another tool's.
        write_skill(&backup.join("theirs"), "theirs");

        recover_interrupted_restore(&db);

        assert_eq!(
            read_skill(&root.join("stranded")).as_deref(),
            Some("old stranded")
        );
        assert_eq!(
            read_skill(&root.join("copied")).as_deref(),
            Some("new copied")
        );
        assert!(!root.join("theirs").exists());
        assert_eq!(
            read_skill(&backup.join("copied")).as_deref(),
            Some("old copied")
        );
        assert_eq!(
            read_skill(&backup.join("theirs")).as_deref(),
            Some("theirs")
        );
        assert!(!backup.join("stranded").exists());

        // An emptied backup is removed.
        fs::remove_dir_all(backup.join("copied")).unwrap();
        fs::remove_dir_all(backup.join("theirs")).unwrap();
        recover_interrupted_restore(&db);
        assert!(!backup.exists());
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
