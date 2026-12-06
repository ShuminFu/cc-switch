use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use zip::write::SimpleFileOptions;
use zip::DateTime;

use crate::error::AppError;
use crate::services::skill::SkillService;

use crate::services::sync_protocol::{localized, MAX_SYNC_ARTIFACT_BYTES};

/// Maximum number of entries allowed in a zip archive.
const MAX_EXTRACT_ENTRIES: usize = 10_000;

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
        let mut visited = HashSet::new();
        mark_visited_dir(&canonical_root, &mut visited)?;
        zip_dir_recursive(
            &canonical_root,
            &canonical_root,
            &mut writer,
            options,
            &mut visited,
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

/// 将同步下载的 `skills.zip` 换入 SSOT 后的待定状态。
///
/// 调用方在数据库导入成功后 `commit()`（删除旧 SSOT 备份），失败时 `rollback()`
/// （恢复旧 SSOT，包括被保留下来的非托管条目）。
#[must_use = "a skills swap must be committed or rolled back"]
pub(crate) struct SkillsSwap {
    ssot: PathBuf,
    /// 旧 SSOT 被重命名后的位置（`<name>.bak-<nonce>`）；换入前 SSOT 不存在时为 `None`
    bak: Option<PathBuf>,
    /// 从旧 SSOT 原样移入新 SSOT 的顶层条目（非托管或隐藏条目）
    preserved: Vec<OsString>,
    nonce: String,
}

impl SkillsSwap {
    /// 数据库导入成功：删除旧 SSOT 备份。删除失败只记录警告，不影响已生效的同步结果。
    pub(crate) fn commit(self) {
        if let Some(bak) = &self.bak {
            if let Err(e) = fs::remove_dir_all(bak) {
                log::warn!(
                    "[Sync] Failed to remove previous skills directory backup {}: {e}",
                    bak.display()
                );
            }
        }
    }

    /// 数据库导入失败：恢复换入前的 SSOT。
    ///
    /// 1. 把保留条目从新 SSOT 移回旧备份；
    /// 2. 新 SSOT → `<name>.failed-<nonce>`；
    /// 3. 旧备份 → SSOT（换入前不存在则保持缺失）；
    /// 4. 删除 failed 目录（若有保留条目未能移回，则保留该目录以免丢数据）。
    pub(crate) fn rollback(self) -> Result<(), AppError> {
        let (parent, name) = split_ssot_path(&self.ssot)?;

        let mut stranded: Vec<String> = Vec::new();
        if let Some(bak) = &self.bak {
            for entry in &self.preserved {
                if let Err(e) = fs::rename(self.ssot.join(entry), bak.join(entry)) {
                    log::warn!(
                        "[Sync] Failed to move preserved skills entry {:?} back during rollback: {e}",
                        entry
                    );
                    stranded.push(entry.to_string_lossy().to_string());
                }
            }
        }

        let failed = parent.join(format!("{name}.failed-{}", self.nonce));
        let ssot_present = fs::symlink_metadata(&self.ssot).is_ok();
        if ssot_present {
            fs::rename(&self.ssot, &failed).map_err(|e| AppError::io(&self.ssot, e))?;
        }

        if let Some(bak) = &self.bak {
            if let Err(e) = fs::rename(bak, &self.ssot) {
                // 尽量把新内容放回原处，旧内容仍完整保留在 bak 中
                if ssot_present {
                    let _ = fs::rename(&failed, &self.ssot);
                }
                return Err(AppError::io(bak, e));
            }
        }

        if !ssot_present {
            return Ok(());
        }
        if stranded.is_empty() {
            if let Err(e) = fs::remove_dir_all(&failed) {
                log::warn!(
                    "[Sync] Failed to remove rolled-back skills directory {}: {e}",
                    failed.display()
                );
            }
            Ok(())
        } else {
            Err(localized(
                "webdav.sync.skills_rollback_preserved_failed",
                format!(
                    "回滚 Skills 时部分本地条目未能移回，已保留在 {}：{}",
                    failed.display(),
                    stranded.join(", ")
                ),
                format!(
                    "Some local skills entries could not be moved back during rollback and were kept in {}: {}",
                    failed.display(),
                    stranded.join(", ")
                ),
            ))
        }
    }
}

/// 将 `skills.zip` 换入 `ssot`，同时保留本地非托管与隐藏条目。
///
/// - `managed`：同步导入**之前**数据库中已安装 skill 的 `directory`（按小写比较）；
/// - 归档解压到同一文件系统上的兄弟目录 `.<name>.incoming-<nonce>`；
/// - 旧 SSOT 的顶层条目若为隐藏条目或不在 `managed` 中，且归档没有同名（不区分大小写）条目，
///   则原样移入新目录（归档同名条目优先）；
/// - 旧 SSOT 重命名为 `<name>.bak-<nonce>`，再把新目录重命名为 SSOT。
///
/// 注意：若用户把 SSOT 本身设为符号链接，换入后它会变成真实目录（与旧实现一致）；
/// 链接本身被移到 bak 并在 `commit()` 时删除，链接指向的目录不会被删除。
pub(crate) fn restore_skills_zip_into(
    ssot: &Path,
    raw: &[u8],
    managed: &HashSet<String>,
) -> Result<SkillsSwap, AppError> {
    let (parent, name) = split_ssot_path(ssot)?;
    fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;

    let nonce = swap_nonce();
    let staging = parent.join(format!(".{name}.incoming-{nonce}"));
    fs::create_dir(&staging).map_err(|e| AppError::io(&staging, e))?;

    if let Err(e) = extract_skills_zip(raw, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }

    let mut preserved: Vec<OsString> = Vec::new();
    let bak = match preserve_and_backup(
        ssot,
        &staging,
        parent,
        name,
        &nonce,
        managed,
        &mut preserved,
    ) {
        Ok(bak) => bak,
        Err(e) => {
            move_entries(&staging, ssot, &preserved);
            let _ = fs::remove_dir_all(&staging);
            return Err(e);
        }
    };

    if let Err(e) = fs::rename(&staging, ssot) {
        if let Some(bak) = &bak {
            if let Err(restore_err) = fs::rename(bak, ssot) {
                log::error!(
                    "[Sync] Failed to restore skills directory from {}: {restore_err}",
                    bak.display()
                );
                // 保留 staging 与 bak，不做任何删除，避免丢失数据
                return Err(AppError::io(&staging, e));
            }
        }
        move_entries(&staging, ssot, &preserved);
        let _ = fs::remove_dir_all(&staging);
        return Err(AppError::io(&staging, e));
    }

    Ok(SkillsSwap {
        ssot: ssot.to_path_buf(),
        bak,
        preserved,
        nonce,
    })
}

/// 把需要保留的旧 SSOT 顶层条目移入 `staging`，再把旧 SSOT 重命名为 bak。
fn preserve_and_backup(
    ssot: &Path,
    staging: &Path,
    parent: &Path,
    name: &str,
    nonce: &str,
    managed: &HashSet<String>,
    preserved: &mut Vec<OsString>,
) -> Result<Option<PathBuf>, AppError> {
    if !ssot.exists() {
        return Ok(None);
    }

    let managed: HashSet<String> = managed.iter().map(|m| m.to_lowercase()).collect();
    let archive_names = top_level_names_lowercase(staging)?;

    for entry in fs::read_dir(ssot).map_err(|e| AppError::io(ssot, e))? {
        let entry = entry.map_err(|e| AppError::io(ssot, e))?;
        let file_name = entry.file_name();
        let lower = file_name.to_string_lossy().to_lowercase();
        let keep_local = lower.starts_with('.') || !managed.contains(&lower);
        if keep_local && !archive_names.contains(&lower) {
            let from = ssot.join(&file_name);
            fs::rename(&from, staging.join(&file_name)).map_err(|e| AppError::io(&from, e))?;
            preserved.push(file_name);
        }
    }

    let bak = parent.join(format!("{name}.bak-{nonce}"));
    fs::rename(ssot, &bak).map_err(|e| AppError::io(ssot, e))?;
    Ok(Some(bak))
}

/// 尽力把 `names` 从 `from` 目录移回 `to` 目录（失败只记录日志）。
fn move_entries(from: &Path, to: &Path, names: &[OsString]) {
    for entry in names {
        if let Err(e) = fs::rename(from.join(entry), to.join(entry)) {
            log::error!(
                "[Sync] Failed to move skills entry {:?} back to {}: {e}",
                entry,
                to.display()
            );
        }
    }
}

fn top_level_names_lowercase(dir: &Path) -> Result<HashSet<String>, AppError> {
    let mut names = HashSet::new();
    for entry in fs::read_dir(dir).map_err(|e| AppError::io(dir, e))? {
        let entry = entry.map_err(|e| AppError::io(dir, e))?;
        names.insert(entry.file_name().to_string_lossy().to_lowercase());
    }
    Ok(names)
}

fn split_ssot_path(ssot: &Path) -> Result<(&Path, &str), AppError> {
    match (ssot.parent(), ssot.file_name().and_then(|n| n.to_str())) {
        (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => Ok((parent, name)),
        _ => Err(localized(
            "webdav.sync.skills_ssot_dir_failed",
            format!("无效的 Skills SSOT 目录: {}", ssot.display()),
            format!("Invalid Skills SSOT directory: {}", ssot.display()),
        )),
    }
}

fn swap_nonce() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{nanos}", std::process::id())
}

/// 解压 `skills.zip` 到 `dest`（`enclosed_name` + 条目数/字节数上限）。
fn extract_skills_zip(raw: &[u8], dest: &Path) -> Result<(), AppError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(raw)).map_err(|e| {
        localized(
            "webdav.sync.skills_zip_parse_failed",
            format!("解析 skills.zip 失败: {e}"),
            format!("Failed to parse skills.zip: {e}"),
        )
    })?;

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
        let out_path = dest.join(safe_name);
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
    Ok(())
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
            Err(_) => path.clone(),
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
                continue;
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
    use super::{copy_entry_with_total_limit, mark_visited_dir, restore_skills_zip_into};
    use std::collections::{BTreeMap, HashSet};
    use std::fs;
    use std::io::{Cursor, Write};
    use std::path::Path;
    use tempfile::tempdir;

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

    // ---------- restore_skills_zip_into ----------

    /// 内存中构造 skills.zip：以 `/` 结尾的名称为目录，其余为文件
    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            if name.ends_with('/') {
                writer.add_directory(*name, options).expect("add dir");
            } else {
                writer.start_file(*name, options).expect("start file");
                writer.write_all(body).expect("write body");
            }
        }
        writer.finish().expect("finish zip").into_inner()
    }

    fn write_file(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
        fs::write(path, body).expect("write file");
    }

    /// 相对路径 → 文件内容（目录为 None），用于逐字节比较目录树
    fn tree(dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
        fn walk(root: &Path, current: &Path, out: &mut BTreeMap<String, Option<Vec<u8>>>) {
            for entry in fs::read_dir(current).expect("read dir").flatten() {
                let path = entry.path();
                let rel = path
                    .strip_prefix(root)
                    .expect("relative")
                    .to_string_lossy()
                    .replace('\\', "/");
                if entry.file_type().expect("file type").is_dir() {
                    out.insert(rel, None);
                    walk(root, &path, out);
                } else {
                    out.insert(rel, Some(fs::read(&path).expect("read file")));
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(dir, dir, &mut out);
        out
    }

    fn top_level(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("read dir")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        names
    }

    fn swap_leftovers(parent: &Path) -> Vec<String> {
        top_level(parent)
            .into_iter()
            .filter(|n| n.contains(".incoming-") || n.contains(".bak-") || n.contains(".failed-"))
            .collect()
    }

    fn managed(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| n.to_lowercase()).collect()
    }

    /// SSOT: a/（托管）、foreign/（非托管）、.hidden/、.skill-meta
    fn seed_ssot(ssot: &Path) {
        write_file(&ssot.join("a").join("SKILL.md"), "managed a");
        write_file(&ssot.join("foreign").join("SKILL.md"), "foreign skill");
        write_file(&ssot.join(".hidden").join("state.json"), "{}");
        write_file(&ssot.join(".skill-meta"), "meta");
    }

    #[test]
    fn restore_preserves_unmanaged_and_hidden_entries() {
        let temp = tempdir().expect("tempdir");
        let ssot = temp.path().join("skills");
        seed_ssot(&ssot);
        let raw = build_zip(&[("b/", b""), ("b/SKILL.md", b"remote b")]);

        let swap = restore_skills_zip_into(&ssot, &raw, &managed(&["a"])).expect("restore");
        swap.commit();

        assert_eq!(
            top_level(&ssot),
            vec![".hidden", ".skill-meta", "b", "foreign"]
        );
        assert_eq!(
            fs::read_to_string(ssot.join("b").join("SKILL.md")).unwrap(),
            "remote b"
        );
        assert_eq!(
            fs::read_to_string(ssot.join("foreign").join("SKILL.md")).unwrap(),
            "foreign skill"
        );
        assert_eq!(
            fs::read_to_string(ssot.join(".hidden").join("state.json")).unwrap(),
            "{}"
        );
        assert_eq!(
            fs::read_to_string(ssot.join(".skill-meta")).unwrap(),
            "meta"
        );
        assert!(swap_leftovers(temp.path()).is_empty());
    }

    #[test]
    fn restore_removes_managed_skills_absent_from_archive() {
        let temp = tempdir().expect("tempdir");
        let ssot = temp.path().join("skills");
        write_file(&ssot.join("foo").join("SKILL.md"), "managed foo");
        write_file(&ssot.join("bar").join("SKILL.md"), "managed bar");
        write_file(&ssot.join("keep").join("SKILL.md"), "managed keep");
        let raw = build_zip(&[("keep/", b""), ("keep/SKILL.md", b"remote keep")]);

        // DB 中为 `Foo`，磁盘上为 `foo/`：托管名比较不区分大小写
        let mut managed_set = managed(&["Foo", "keep"]);
        // 调用方未小写化时同样按小写比较
        managed_set.insert("BAR".to_string());

        let swap = restore_skills_zip_into(&ssot, &raw, &managed_set).expect("restore");
        swap.commit();

        assert_eq!(top_level(&ssot), vec!["keep"]);
        assert_eq!(
            fs::read_to_string(ssot.join("keep").join("SKILL.md")).unwrap(),
            "remote keep"
        );
        assert!(swap_leftovers(temp.path()).is_empty());
    }

    #[test]
    fn restore_archive_wins_over_unmanaged_same_name() {
        let temp = tempdir().expect("tempdir");
        let ssot = temp.path().join("skills");
        write_file(&ssot.join("foreign").join("SKILL.md"), "local foreign");
        write_file(&ssot.join("foreign").join("local-only.txt"), "local");
        write_file(&ssot.join("Other").join("SKILL.md"), "local other");
        let raw = build_zip(&[
            ("foreign/", b""),
            ("foreign/SKILL.md", b"remote foreign"),
            ("other/", b""),
            ("other/SKILL.md", b"remote other"),
        ]);

        let swap = restore_skills_zip_into(&ssot, &raw, &HashSet::new()).expect("restore");
        swap.commit();

        assert_eq!(top_level(&ssot), vec!["foreign", "other"]);
        assert_eq!(
            fs::read_to_string(ssot.join("foreign").join("SKILL.md")).unwrap(),
            "remote foreign"
        );
        assert!(
            !ssot.join("foreign").join("local-only.txt").exists(),
            "the archive entry replaces the local one instead of merging"
        );
        assert_eq!(
            fs::read_to_string(ssot.join("other").join("SKILL.md")).unwrap(),
            "remote other"
        );
        assert!(swap_leftovers(temp.path()).is_empty());
    }

    #[test]
    fn rollback_restores_previous_tree_including_preserved_entries() {
        let temp = tempdir().expect("tempdir");
        let ssot = temp.path().join("skills");
        seed_ssot(&ssot);
        let before = tree(&ssot);
        let raw = build_zip(&[
            ("b/", b""),
            ("b/SKILL.md", b"remote b"),
            ("a/", b""),
            ("a/SKILL.md", b"remote a"),
        ]);

        let swap = restore_skills_zip_into(&ssot, &raw, &managed(&["a"])).expect("restore");
        assert_ne!(tree(&ssot), before, "the swap must have taken effect");
        swap.rollback().expect("rollback");

        assert_eq!(
            tree(&ssot),
            before,
            "SSOT must be byte-identical after rollback"
        );
        assert!(swap_leftovers(temp.path()).is_empty());
    }

    #[test]
    fn commit_removes_backup() {
        let temp = tempdir().expect("tempdir");
        let ssot = temp.path().join("skills");
        seed_ssot(&ssot);
        let raw = build_zip(&[("b/", b""), ("b/SKILL.md", b"remote b")]);

        let swap = restore_skills_zip_into(&ssot, &raw, &managed(&["a"])).expect("restore");
        let leftovers = swap_leftovers(temp.path());
        assert_eq!(leftovers.len(), 1, "only the backup exists before commit");
        assert!(leftovers[0].starts_with("skills.bak-"), "{leftovers:?}");

        swap.commit();
        assert!(swap_leftovers(temp.path()).is_empty());
        assert!(ssot.join("b").join("SKILL.md").is_file());
    }

    #[test]
    fn restore_into_missing_ssot_and_rollback_leaves_it_absent() {
        let temp = tempdir().expect("tempdir");
        let ssot = temp.path().join("skills");
        let raw = build_zip(&[("b/", b""), ("b/SKILL.md", b"remote b")]);

        let swap = restore_skills_zip_into(&ssot, &raw, &HashSet::new()).expect("restore");
        assert!(ssot.join("b").join("SKILL.md").is_file());
        swap.rollback().expect("rollback");

        assert!(!ssot.exists());
        assert!(swap_leftovers(temp.path()).is_empty());
    }

    #[test]
    fn restore_with_corrupt_zip_leaves_ssot_untouched() {
        let temp = tempdir().expect("tempdir");
        let ssot = temp.path().join("skills");
        seed_ssot(&ssot);
        let before = tree(&ssot);

        assert!(restore_skills_zip_into(&ssot, b"not a zip", &managed(&["a"])).is_err());

        assert_eq!(tree(&ssot), before);
        assert!(swap_leftovers(temp.path()).is_empty());
    }
}
