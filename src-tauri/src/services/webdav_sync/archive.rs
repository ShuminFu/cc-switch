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
    zip_dir_to(&source, dest_path)
}

/// 把 `source` 目录树打包为 `dest_zip`。
///
/// - 条目名取自遍历时的**逻辑**路径（链接按链接名存放），按文件名排序，时间戳固定，
///   同一棵树两次打包得到相同字节；
/// - 以 `.` 开头的条目、指向根目录之外的链接与悬空链接被跳过（记录警告）；
/// - 指向当前递归路径上祖先目录的链接（环）被跳过；指向兄弟目录的链接会被跟随，
///   兄弟目录本身仍以自己的名称完整打包。
pub(crate) fn zip_dir_to(source: &Path, dest_zip: &Path) -> Result<(), AppError> {
    if let Some(parent) = dest_zip.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let file = fs::File::create(dest_zip).map_err(|e| AppError::io(dest_zip, e))?;
    let mut writer = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());

    if source.exists() {
        let canonical_root = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
        let mut walk = ZipWalk {
            root: canonical_root.clone(),
            writer: &mut writer,
            options,
            ancestors: vec![canonical_root.clone()],
            emitted: HashSet::new(),
        };
        walk.zip_dir(&canonical_root, "")?;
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

/// `zip_dir_to` 的遍历状态
struct ZipWalk<'a, W: Write + std::io::Seek> {
    /// 规范化后的根目录：链接目标必须位于其中
    root: PathBuf,
    writer: &'a mut zip::ZipWriter<W>,
    options: SimpleFileOptions,
    /// 当前递归路径上各目录的规范化路径（含根目录），用于识别指向祖先的链接环
    ancestors: Vec<PathBuf>,
    /// 已写入的条目名：只用于跳过有损文件名转换造成的重名
    emitted: HashSet<String>,
}

impl<W: Write + std::io::Seek> ZipWalk<'_, W> {
    /// 打包 `current`（规范化路径）下的条目，条目名以逻辑前缀 `prefix` 开头
    fn zip_dir(&mut self, current: &Path, prefix: &str) -> Result<(), AppError> {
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

            // 比较与读取都用规范化路径，条目名只由逻辑前缀构造
            let real_path = match fs::canonicalize(&path) {
                Ok(p) if p.starts_with(&self.root) => p,
                Ok(_) => {
                    log::warn!(
                        "[WebDAV] Skipping symlink outside skills root: {}",
                        path.display()
                    );
                    continue;
                }
                Err(e) => {
                    log::warn!(
                        "[WebDAV] Skipping unresolvable entry (dangling symlink?): {}: {e}",
                        path.display()
                    );
                    continue;
                }
            };

            let rel = if prefix.is_empty() {
                name_str.to_string()
            } else {
                format!("{prefix}/{name_str}")
            };

            if real_path.is_dir() {
                if self.ancestors.contains(&real_path) {
                    log::warn!(
                        "[WebDAV] Skipping symlink cycle: {} -> {}",
                        path.display(),
                        real_path.display()
                    );
                    continue;
                }
                let dir_name = format!("{rel}/");
                if !self.emitted.insert(dir_name.clone()) {
                    log::warn!("[WebDAV] Skipping duplicate ZIP entry name: {dir_name}");
                    continue;
                }
                self.writer
                    .add_directory(dir_name, self.options)
                    .map_err(|e| {
                        localized(
                            "webdav.sync.zip_add_directory_failed",
                            format!("写入 ZIP 目录失败: {e}"),
                            format!("Failed to write ZIP directory entry: {e}"),
                        )
                    })?;
                self.ancestors.push(real_path.clone());
                let result = self.zip_dir(&real_path, &rel);
                self.ancestors.pop();
                result?;
            } else if real_path.is_file() {
                if !self.emitted.insert(rel.clone()) {
                    log::warn!("[WebDAV] Skipping duplicate ZIP entry name: {rel}");
                    continue;
                }
                let mut file =
                    fs::File::open(&real_path).map_err(|e| AppError::io(&real_path, e))?;
                self.writer.start_file(&rel, self.options).map_err(|e| {
                    localized(
                        "webdav.sync.zip_start_file_failed",
                        format!("写入 ZIP 文件头失败: {e}"),
                        format!("Failed to start ZIP file entry: {e}"),
                    )
                })?;
                std::io::copy(&mut file, self.writer).map_err(|e| {
                    localized(
                        "webdav.sync.zip_write_file_failed",
                        format!("写入 ZIP 文件内容失败 ({}): {e}", real_path.display()),
                        format!(
                            "Failed to write ZIP file content ({}): {e}",
                            real_path.display()
                        ),
                    )
                })?;
            } else {
                // FIFO、套接字等特殊文件：打开可能阻塞，且无法在其他设备上还原
                log::warn!(
                    "[WebDAV] Skipping non-regular file: {}",
                    real_path.display()
                );
            }
        }
        Ok(())
    }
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
    use super::{copy_entry_with_total_limit, restore_skills_zip_into, zip_dir_to};
    use std::collections::{BTreeMap, HashSet};
    use std::fs;
    use std::io::{Cursor, Write};
    use std::path::Path;
    use tempfile::tempdir;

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

    // ---------- zip_dir_to ----------

    /// 读取 ZIP：条目名 → 文件内容（目录条目为 None）
    #[cfg_attr(not(unix), allow(dead_code))]
    fn zip_entries(zip_path: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
        use std::io::Read;
        let file = fs::File::open(zip_path).expect("open zip");
        let mut archive = zip::ZipArchive::new(file).expect("read zip");
        let mut out = BTreeMap::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).expect("entry");
            let name = entry.name().to_string();
            if entry.is_dir() {
                out.insert(name, None);
            } else {
                let mut body = Vec::new();
                entry.read_to_end(&mut body).expect("read entry");
                out.insert(name, Some(body));
            }
        }
        out
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    fn zip_tree(source: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
        let out = source.parent().expect("parent").join("out.zip");
        zip_dir_to(source, &out).expect("zip succeeds");
        zip_entries(&out)
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    fn file_entry(body: &str) -> Option<Vec<u8>> {
        Some(body.as_bytes().to_vec())
    }

    #[test]
    #[cfg(unix)]
    fn zip_handles_file_symlink_without_duplicate_error() {
        use std::os::unix::fs::symlink;
        let temp = tempdir().expect("tempdir");
        let root = temp.path().join("skills");
        write_file(&root.join("a").join("SKILL.md"), "skill a");
        write_file(&root.join("b").join("LICENSE"), "MIT");
        symlink("../b/LICENSE", root.join("a").join("LICENSE")).expect("file symlink");

        let entries = zip_tree(&root);

        assert_eq!(entries.get("a/LICENSE"), Some(&file_entry("MIT")));
        assert_eq!(entries.get("b/LICENSE"), Some(&file_entry("MIT")));
        assert_eq!(entries.get("a/SKILL.md"), Some(&file_entry("skill a")));
    }

    #[test]
    #[cfg(unix)]
    fn zip_skips_dangling_symlink() {
        use std::os::unix::fs::symlink;
        let temp = tempdir().expect("tempdir");
        let root = temp.path().join("skills");
        write_file(&root.join("a").join("SKILL.md"), "skill a");
        symlink("../missing", root.join("a").join("broken")).expect("dangling symlink");

        let entries = zip_tree(&root);

        assert_eq!(
            entries.keys().cloned().collect::<Vec<_>>(),
            vec!["a/".to_string(), "a/SKILL.md".to_string()]
        );
    }

    #[test]
    #[cfg(unix)]
    fn zip_keeps_real_dir_when_dir_symlink_sorts_first() {
        use std::os::unix::fs::symlink;
        let temp = tempdir().expect("tempdir");
        let root = temp.path().join("skills");
        write_file(&root.join("b").join("SKILL.md"), "skill b");
        write_file(&root.join("b").join("sub").join("x.txt"), "x");
        fs::create_dir_all(root.join("a")).expect("create a");
        // `a/link` 先于 `b` 被遍历：不能因此把真实的 `b/` 当成已访问而漏掉
        symlink("../b", root.join("a").join("link")).expect("dir symlink");

        let entries = zip_tree(&root);

        let expected: BTreeMap<String, Option<Vec<u8>>> = [
            ("a/", None),
            ("a/link/", None),
            ("a/link/SKILL.md", file_entry("skill b")),
            ("a/link/sub/", None),
            ("a/link/sub/x.txt", file_entry("x")),
            ("b/", None),
            ("b/SKILL.md", file_entry("skill b")),
            ("b/sub/", None),
            ("b/sub/x.txt", file_entry("x")),
        ]
        .into_iter()
        .map(|(name, body)| (name.to_string(), body))
        .collect();
        assert_eq!(entries, expected);
    }

    #[test]
    #[cfg(unix)]
    fn zip_skips_symlink_cycle() {
        use std::os::unix::fs::symlink;
        let temp = tempdir().expect("tempdir");
        let root = temp.path().join("skills");
        write_file(&root.join("b").join("SKILL.md"), "skill b");
        symlink("..", root.join("b").join("loop")).expect("cycle symlink");
        symlink(".", root.join("b").join("self")).expect("self symlink");

        let entries = zip_tree(&root);

        assert_eq!(
            entries.keys().cloned().collect::<Vec<_>>(),
            vec!["b/".to_string(), "b/SKILL.md".to_string()]
        );
    }

    /// 包含所有链接形态的树：兄弟文件链接、悬空链接、先于目标排序的目录链接、环、根外链接
    #[cfg(unix)]
    fn seed_linked_tree(root: &Path, outside: &Path) {
        use std::os::unix::fs::symlink;
        write_file(&root.join("b").join("SKILL.md"), "skill b");
        write_file(&root.join("b").join("LICENSE"), "MIT");
        write_file(&root.join("b").join("sub").join("x.txt"), "x");
        write_file(&root.join("a").join("SKILL.md"), "skill a");
        write_file(&root.join(".hidden").join("state.json"), "{}");
        write_file(&outside.join("secret.txt"), "outside");
        symlink("../b/LICENSE", root.join("a").join("LICENSE")).expect("file link");
        symlink("../missing", root.join("a").join("broken")).expect("dangling link");
        symlink("../b", root.join("a").join("link")).expect("dir link");
        symlink("..", root.join("b").join("loop")).expect("cycle link");
        symlink(outside, root.join("a").join("outside")).expect("outside link");
    }

    #[test]
    #[cfg(unix)]
    fn zip_output_is_deterministic() {
        let temp = tempdir().expect("tempdir");
        let root = temp.path().join("skills");
        seed_linked_tree(&root, &temp.path().join("outside"));

        let first = temp.path().join("first.zip");
        let second = temp.path().join("second.zip");
        zip_dir_to(&root, &first).expect("first zip");
        zip_dir_to(&root, &second).expect("second zip");
        assert_eq!(
            fs::read(&first).expect("read first"),
            fs::read(&second).expect("read second"),
            "zipping the same tree twice must give identical bytes"
        );

        let entries = zip_entries(&first);
        let names: Vec<&str> = entries.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            vec![
                "a/",
                "a/LICENSE",
                "a/SKILL.md",
                "a/link/",
                "a/link/LICENSE",
                "a/link/SKILL.md",
                "a/link/sub/",
                "a/link/sub/x.txt",
                "b/",
                "b/LICENSE",
                "b/SKILL.md",
                "b/sub/",
                "b/sub/x.txt",
            ],
            "logical names only; no loop/, broken, outside or hidden entries"
        );

        // 打包结果可以被同步恢复逻辑原样还原（链接内容以普通文件形式落盘）
        let ssot = temp.path().join("restored");
        let raw = fs::read(&first).expect("read zip");
        restore_skills_zip_into(&ssot, &raw, &HashSet::new())
            .expect("restore")
            .commit();
        assert_eq!(
            fs::read_to_string(ssot.join("a").join("link").join("sub").join("x.txt"))
                .expect("read restored"),
            "x"
        );
        assert_eq!(
            fs::read_to_string(ssot.join("b").join("SKILL.md")).expect("read restored"),
            "skill b"
        );
    }
}
