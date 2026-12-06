use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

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

pub(crate) fn restore_skills_zip(raw: &[u8]) -> Result<(), AppError> {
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
    let bak = ssot.with_extension("bak");

    if ssot.exists() {
        if bak.exists() {
            let _ = fs::remove_dir_all(&bak);
        }
        fs::rename(&ssot, &bak).map_err(|e| AppError::io(&ssot, e))?;
    }

    if let Err(e) = copy_dir_recursive(&extracted, &ssot) {
        if bak.exists() {
            let _ = fs::remove_dir_all(&ssot);
            let _ = fs::rename(&bak, &ssot);
        }
        return Err(e);
    }

    let _ = fs::remove_dir_all(&bak);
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
        if path.is_dir() {
            copy_dir_recursive_inner(&path, &dest_path, visited)?;
        } else {
            fs::copy(&path, &dest_path).map_err(|e| AppError::io(&dest_path, e))?;
        }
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
    use super::{
        copy_entry_with_total_limit, mark_visited_dir, restore_skills_zip, zip_skills_ssot,
    };
    use crate::services::skill::SkillService;
    use crate::settings::{update_settings, AppSettings};
    use serial_test::serial;
    use std::collections::{BTreeSet, HashSet};
    use std::ffi::OsString;
    use std::fs;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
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

    fn zip_ssot_bytes(out_dir: &Path, name: &str) -> Vec<u8> {
        let dest = out_dir.join(name);
        zip_skills_ssot(&dest).expect("zip skills ssot");
        fs::read(&dest).expect("read skills zip")
    }

    fn zip_entry_names(bytes: &[u8]) -> BTreeSet<String> {
        let archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("parse skills zip");
        archive.file_names().map(str::to_string).collect()
    }

    fn string_set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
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

        restore_skills_zip(&first).expect("restore skills zip");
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
