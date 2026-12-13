//! Skill ZIP 安全解压与仓库参数校验。
//!
//! GitHub 仓库下载（`download_and_extract`）与本地 ZIP 安装（`extract_local_zip`）
//! 共用 [`extract_zip_safely`]：
//! - 先整体扫描：条目数、声明的解压后体积、每个条目路径都必须合法，任何一项不满足都在
//!   写入任何文件之前拒绝整个归档；
//! - 路径按 `Path` 组件处理（而不是字符串前缀），拒绝绝对路径、`..`、盘符前缀；
//! - 实际写入时再按真实字节数累计限额（防止声明大小造假）；
//! - Unix 上保留可执行位。

use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Component, Path, PathBuf};

use crate::error::format_skill_error;

/// 单个归档允许的最大条目数
pub(crate) const MAX_SKILL_ARCHIVE_ENTRIES: usize = 20_000;
/// 单个归档允许的最大解压后总字节数（512 MiB）
pub(crate) const MAX_SKILL_ARCHIVE_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
/// 仓库归档下载大小上限（100 MiB）
pub(crate) const MAX_SKILL_ARCHIVE_DOWNLOAD_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub(crate) struct ExtractLimits {
    pub max_entries: usize,
    pub max_total_bytes: u64,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_SKILL_ARCHIVE_ENTRIES,
            max_total_bytes: MAX_SKILL_ARCHIVE_UNCOMPRESSED_BYTES,
        }
    }
}

/// 解压结果：归档中的 symlink 条目（落地路径，目标文本），由调用方安全解析。
pub(crate) type ExtractedSymlinks = Vec<(PathBuf, String)>;

/// 解压过程中已消耗的条目数与字节数。symlink 解析时复制的内容继续记入同一预算，
/// 使“解压 + 解析 symlink”整体不超过 [`ExtractLimits`]。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ExtractBudget {
    limits: ExtractLimits,
    entries: usize,
    bytes: u64,
}

impl ExtractBudget {
    pub(crate) fn new(limits: ExtractLimits) -> Self {
        Self {
            limits,
            entries: 0,
            bytes: 0,
        }
    }

    pub(crate) fn charge_entry(&mut self) -> anyhow::Result<()> {
        let next = self.entries.saturating_add(1);
        if next > self.limits.max_entries {
            return Err(too_many_entries_error(next, self.limits.max_entries));
        }
        self.entries = next;
        Ok(())
    }

    pub(crate) fn charge_bytes(&mut self, n: u64) -> anyhow::Result<()> {
        let next = self.bytes.saturating_add(n);
        if next > self.limits.max_total_bytes {
            return Err(too_large_error(self.limits.max_total_bytes));
        }
        self.bytes = next;
        Ok(())
    }
}

/// [`extract_zip_safely`] 的返回值。
#[derive(Debug)]
pub(crate) struct Extracted {
    pub symlinks: ExtractedSymlinks,
    pub budget: ExtractBudget,
}

fn mib(bytes: u64) -> String {
    (bytes / 1024 / 1024).to_string()
}

pub(crate) fn too_large_error(limit: u64) -> anyhow::Error {
    anyhow::anyhow!(format_skill_error(
        "ARCHIVE_TOO_LARGE",
        &[("limitMb", &mib(limit))],
        Some("checkZipContent"),
    ))
}

fn too_many_entries_error(count: usize, limit: usize) -> anyhow::Error {
    anyhow::anyhow!(format_skill_error(
        "ARCHIVE_TOO_MANY_ENTRIES",
        &[("count", &count.to_string()), ("limit", &limit.to_string())],
        Some("checkZipContent"),
    ))
}

fn unsafe_entry_error(entry: &str) -> anyhow::Error {
    anyhow::anyhow!(format_skill_error(
        "UNSAFE_ARCHIVE_ENTRY",
        &[("entry", entry)],
        Some("checkZipContent"),
    ))
}

pub(crate) fn download_too_large_error(limit: u64) -> anyhow::Error {
    anyhow::anyhow!(format_skill_error(
        "DOWNLOAD_TOO_LARGE",
        &[("limitMb", &mib(limit))],
        Some("checkRepoUrl"),
    ))
}

/// 把归档内的原始条目名转换为安全的相对路径组件序列。
///
/// 同时识别 `/` 与 `\` 分隔符（Windows 上 `\` 也是分隔符），忽略空组件与 `.`，
/// 遇到 `..`、绝对路径或盘符前缀时返回 `None`。
fn safe_components(raw: &str) -> Option<Vec<String>> {
    if raw.contains('\0') {
        return None;
    }
    if raw.starts_with('/') || raw.starts_with('\\') || has_drive_prefix(raw) {
        return None;
    }
    let mut parts = Vec::new();
    for piece in raw.split(['/', '\\']) {
        if piece.is_empty() || piece == "." {
            continue;
        }
        if piece == ".." {
            return None;
        }
        // `:` 在 Windows 上是盘符/备用数据流（ADS）语法，其他平台上是合法文件名字符
        if cfg!(windows) && piece.contains(':') {
            return None;
        }
        // 再用 Path 组件做一次平台相关的兜底检查
        let mut comps = Path::new(piece).components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(_)), None) => {}
            _ => return None,
        }
        parts.push(piece.to_string());
    }
    Some(parts)
}

/// `C:`、`C:\x`、`c:x` 之类的盘符前缀：在所有平台上都拒绝，
/// 避免归档在 Windows 上被解释为指向其他盘符的路径。
fn has_drive_prefix(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

struct PlannedEntry {
    index: usize,
    relative: PathBuf,
    is_dir: bool,
    is_symlink: bool,
    unix_mode: Option<u32>,
}

/// 安全解压 ZIP 到 `dest`。
///
/// `strip_root = true` 时去掉第一个条目的顶层目录（GitHub 归档格式 `repo-branch/...`），
/// 不在该顶层目录下的条目被忽略。
pub(crate) fn extract_zip_safely<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    dest: &Path,
    strip_root: bool,
    limits: ExtractLimits,
) -> anyhow::Result<Extracted> {
    if archive.is_empty() {
        return Err(anyhow::anyhow!(format_skill_error(
            "EMPTY_ARCHIVE",
            &[],
            Some("checkZipContent"),
        )));
    }
    if archive.len() > limits.max_entries {
        return Err(too_many_entries_error(archive.len(), limits.max_entries));
    }

    // 第一遍：只读元数据做完整校验，不写任何文件
    let mut root: Option<String> = None;
    let mut declared_total: u64 = 0;
    let mut plan = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let raw_name = entry.name().to_string();
        let components = safe_components(&raw_name).ok_or_else(|| unsafe_entry_error(&raw_name))?;
        // zip 自身的 enclosed_name 也必须认可该条目
        if entry.enclosed_name().is_none() {
            return Err(unsafe_entry_error(&raw_name));
        }

        declared_total = declared_total.saturating_add(entry.size());
        if declared_total > limits.max_total_bytes {
            return Err(too_large_error(limits.max_total_bytes));
        }

        let relative: Vec<String> = if strip_root {
            let Some(first) = components.first() else {
                continue;
            };
            let root_name = root.get_or_insert_with(|| first.clone());
            if first != root_name {
                continue;
            }
            components[1..].to_vec()
        } else {
            components
        };
        if relative.is_empty() {
            continue;
        }

        plan.push(PlannedEntry {
            index,
            relative: relative.iter().collect(),
            is_dir: entry.is_dir(),
            is_symlink: entry.is_symlink(),
            unix_mode: entry.unix_mode(),
        });
    }

    // 第二遍：写入，按真实字节数累计限额
    fs::create_dir_all(dest)?;
    let mut written_total: u64 = 0;
    let entries_written = plan.len();
    let mut symlinks = Vec::new();
    for item in plan {
        let outpath = dest.join(&item.relative);
        debug_assert!(outpath.starts_with(dest));
        let mut entry = archive.by_index(item.index)?;

        if item.is_symlink {
            let mut target = Vec::new();
            copy_with_limit(
                &mut entry,
                &mut target,
                &mut written_total,
                limits.max_total_bytes,
            )?;
            symlinks.push((outpath, String::from_utf8_lossy(&target).trim().to_string()));
        } else if item.is_dir {
            fs::create_dir_all(&outpath)?;
        } else {
            if let Some(parent) = outpath.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut outfile = fs::File::create(&outpath)?;
            copy_with_limit(
                &mut entry,
                &mut outfile,
                &mut written_total,
                limits.max_total_bytes,
            )?;
            drop(outfile);
            apply_unix_mode(&outpath, item.unix_mode)?;
        }
    }

    let mut budget = ExtractBudget::new(limits);
    budget.entries = entries_written;
    budget.bytes = written_total;
    Ok(Extracted { symlinks, budget })
}

fn copy_with_limit<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    total: &mut u64,
    max_total: u64,
) -> anyhow::Result<()> {
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            return Ok(());
        }
        if total.saturating_add(n as u64) > max_total {
            return Err(too_large_error(max_total));
        }
        writer.write_all(&buffer[..n])?;
        *total += n as u64;
    }
}

#[cfg(unix)]
fn apply_unix_mode(path: &Path, mode: Option<u32>) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(mode) = mode {
        if mode & 0o111 != 0 {
            let mut perms = fs::metadata(path)?.permissions();
            perms.set_mode(perms.mode() | (mode & 0o111));
            fs::set_permissions(path, perms)?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn apply_unix_mode(_path: &Path, _mode: Option<u32>) -> std::io::Result<()> {
    Ok(())
}

// ========== 仓库参数校验 ==========

/// 校验 GitHub owner / repo 名：`[A-Za-z0-9._-]+`，且不是 `.` / `..`。
pub fn validate_repo_segment(kind: &str, value: &str) -> Result<(), String> {
    let ok = !value.is_empty()
        && value.len() <= 100
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if ok {
        Ok(())
    } else {
        Err(format!("Invalid skill repo {kind}: '{value}'"))
    }
}

/// 按 `git check-ref-format` 的主要规则校验分支名，额外禁止 URL 特殊字符。
/// 空字符串表示“使用默认分支”，允许。
pub fn validate_branch_name(branch: &str) -> Result<(), String> {
    if branch.is_empty() {
        return Ok(());
    }
    let invalid = || Err(format!("Invalid skill repo branch: '{branch}'"));
    if branch.len() > 255
        || branch.starts_with('-')
        || branch.starts_with('/')
        || branch.ends_with('/')
        || branch.ends_with('.')
        || branch.ends_with(".lock")
        || branch.contains("..")
        || branch.contains("//")
        || branch.contains("@{")
        || branch == "@"
    {
        return invalid();
    }
    for ch in branch.chars() {
        if ch.is_whitespace()
            || ch.is_control()
            || matches!(ch, '~' | '^' | ':' | '?' | '*' | '[' | '\\' | '#' | '%')
        {
            return invalid();
        }
    }
    if branch.split('/').any(|c| c.starts_with('.')) {
        return invalid();
    }
    Ok(())
}

/// 构造仓库归档 URL：每个路径段单独百分号编码，分支中的 `/` 作为段分隔符。
pub(crate) fn build_archive_url(
    base: &url::Url,
    owner: &str,
    name: &str,
    branch: &str,
) -> anyhow::Result<url::Url> {
    validate_repo_segment("owner", owner).map_err(anyhow::Error::msg)?;
    validate_repo_segment("name", name).map_err(anyhow::Error::msg)?;
    validate_branch_name(branch).map_err(anyhow::Error::msg)?;
    if branch.is_empty() {
        anyhow::bail!("Branch must not be empty");
    }

    let mut url = base.clone();
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| anyhow::anyhow!("Invalid archive base URL"))?;
        segments.pop_if_empty();
        segments.extend([owner, name, "archive", "refs", "heads"]);
        let parts: Vec<&str> = branch.split('/').collect();
        let (last, init) = parts.split_last().expect("non-empty branch");
        segments.extend(init.iter().copied());
        segments.push(&format!("{last}.zip"));
    }
    Ok(url)
}

/// 只允许重定向到 GitHub 归档相关主机（https）。
pub(crate) fn is_allowed_archive_redirect(url: &url::Url) -> bool {
    url.scheme() == "https" && matches!(url.host_str(), Some("github.com" | "codeload.github.com"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use zip::write::SimpleFileOptions;

    fn build_zip(entries: &[(&str, &[u8])]) -> zip::ZipArchive<Cursor<Vec<u8>>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in entries {
            if name.ends_with('/') {
                writer
                    .add_directory(*name, SimpleFileOptions::default())
                    .unwrap();
            } else {
                writer
                    .start_file(*name, SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(data).unwrap();
            }
        }
        let cursor = writer.finish().unwrap();
        zip::ZipArchive::new(cursor).unwrap()
    }

    fn files_under(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    out.extend(files_under(&p));
                }
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn rejects_traversal_and_absolute_entries_without_writing() {
        for evil in [
            "root/../evil",
            "root/a/../../evil",
            "root/..\\..\\evil",
            "/etc/evil",
        ] {
            let outer = tempfile::tempdir().unwrap();
            let dest = outer.path().join("dest");
            let mut archive =
                build_zip(&[("root/", b""), ("root/SKILL.md", b"ok"), (evil, b"pwned")]);
            for strip in [true, false] {
                let err = extract_zip_safely(&mut archive, &dest, strip, ExtractLimits::default())
                    .expect_err(evil);
                assert!(
                    err.to_string().contains("UNSAFE_ARCHIVE_ENTRY"),
                    "{evil}: {err}"
                );
            }
            assert!(!dest.exists(), "{evil}: nothing may be written");
            assert!(!outer.path().join("evil").exists());
        }
    }

    #[test]
    fn drive_prefixed_entries_are_rejected_on_every_platform() {
        for evil in ["C:/evil", "c:evil", "D:\\evil", "C:"] {
            assert!(safe_components(evil).is_none(), "{evil:?}");
        }
        for evil in ["../evil", "a/../../evil", "/abs", "\\abs"] {
            assert!(safe_components(evil).is_none(), "{evil:?}");
        }
    }

    #[test]
    fn colon_in_entry_names_is_only_rejected_on_windows() {
        let parsed = safe_components("root/docs/note: v1.md");
        if cfg!(windows) {
            assert!(parsed.is_none());
        } else {
            assert_eq!(
                parsed.unwrap(),
                vec![
                    "root".to_string(),
                    "docs".to_string(),
                    "note: v1.md".to_string()
                ]
            );
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn colon_entries_extract_on_non_windows() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut archive = build_zip(&[
            ("repo-main/", b""),
            ("repo-main/skill/SKILL.md", b"hi"),
            ("repo-main/skill/ref:12.txt", b"colon"),
        ]);
        extract_zip_safely(&mut archive, &dest, true, ExtractLimits::default()).unwrap();
        assert_eq!(fs::read(dest.join("skill/ref:12.txt")).unwrap(), b"colon");
    }

    #[test]
    fn double_slash_entries_stay_inside_destination() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut archive = build_zip(&[("root/", b""), ("root//tmp/evil", b"x")]);
        extract_zip_safely(&mut archive, &dest, true, ExtractLimits::default()).unwrap();
        for path in files_under(outer.path()) {
            assert!(path.starts_with(&dest), "escaped: {}", path.display());
        }
        assert!(dest.join("tmp").join("evil").exists());
    }

    #[test]
    fn strips_root_by_components() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut archive = build_zip(&[
            ("repo-main/", b""),
            ("repo-main/skill/SKILL.md", b"hi"),
            ("other/ignored.txt", b"no"),
        ]);
        extract_zip_safely(&mut archive, &dest, true, ExtractLimits::default()).unwrap();
        assert_eq!(fs::read(dest.join("skill/SKILL.md")).unwrap(), b"hi");
        assert!(!dest.join("ignored.txt").exists());
        assert!(!dest.join("other").exists());
    }

    #[test]
    fn rejects_archives_over_entry_or_byte_limits_before_writing() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut archive = build_zip(&[("a.txt", b"1"), ("b.txt", b"2"), ("c.txt", b"3")]);
        let err = extract_zip_safely(
            &mut archive,
            &dest,
            false,
            ExtractLimits {
                max_entries: 2,
                max_total_bytes: 1024,
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("ARCHIVE_TOO_MANY_ENTRIES"));
        assert!(!dest.exists());

        let big = vec![b'x'; 4096];
        let mut archive = build_zip(&[("small.txt", b"1"), ("big.bin", &big)]);
        let err = extract_zip_safely(
            &mut archive,
            &dest,
            false,
            ExtractLimits {
                max_entries: 10,
                max_total_bytes: 1024,
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("ARCHIVE_TOO_LARGE"));
        assert!(!dest.exists(), "byte limit must be enforced before writing");
    }

    #[cfg(unix)]
    #[test]
    fn preserves_executable_bit() {
        use std::os::unix::fs::PermissionsExt;
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(
                "root/skill/run.sh",
                SimpleFileOptions::default().unix_permissions(0o755),
            )
            .unwrap();
        writer.write_all(b"#!/bin/sh\necho hi\n").unwrap();
        writer
            .start_file(
                "root/skill/data.txt",
                SimpleFileOptions::default().unix_permissions(0o644),
            )
            .unwrap();
        writer.write_all(b"data").unwrap();
        let mut archive = zip::ZipArchive::new(writer.finish().unwrap()).unwrap();

        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        extract_zip_safely(&mut archive, &dest, true, ExtractLimits::default()).unwrap();
        let mode = fs::metadata(dest.join("skill/run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0, "script must stay executable: {mode:o}");
        let data_mode = fs::metadata(dest.join("skill/data.txt"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(data_mode & 0o111, 0);
    }

    #[test]
    fn branch_validation_rules() {
        for ok in [
            "main",
            "master",
            "feature/x",
            "v1.2.3",
            "release-2024_01",
            "",
        ] {
            assert!(validate_branch_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "../../../releases/download/v1/payload",
            "a..b",
            "a?b",
            "a#b",
            "a%2e",
            "a\\b",
            "a b",
            "a\tb",
            "a\u{7}b",
            "-rf",
            "/main",
            "main/",
            "main.lock",
            ".hidden",
            "a/.b",
            "a//b",
            "a@{1}",
        ] {
            assert!(validate_branch_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn repo_segment_validation_rules() {
        for ok in ["anthropics", "my.repo", "a_b-c", "X1"] {
            assert!(validate_repo_segment("owner", ok).is_ok(), "{ok}");
        }
        for bad in ["", ".", "..", "a/b", "a b", "a?b", "a%2f", "a\\b"] {
            assert!(validate_repo_segment("owner", bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn archive_url_uses_encoded_segments() {
        let base = url::Url::parse("https://github.com/").unwrap();
        let url = build_archive_url(&base, "anthropics", "skills", "feature/x").unwrap();
        assert_eq!(
            url.as_str(),
            "https://github.com/anthropics/skills/archive/refs/heads/feature/x.zip"
        );
        assert!(build_archive_url(&base, "evil", "x", "../../../releases/download/v1/p").is_err());
        assert!(build_archive_url(&base, "..", "x", "main").is_err());
    }

    #[test]
    fn redirect_allow_list() {
        let ok = |s: &str| is_allowed_archive_redirect(&url::Url::parse(s).unwrap());
        assert!(ok("https://codeload.github.com/a/b/zip/refs/heads/main"));
        assert!(ok("https://github.com/a/b/archive/refs/heads/main.zip"));
        assert!(!ok("https://evil.example.com/payload.zip"));
        assert!(!ok("http://codeload.github.com/a/b/zip/refs/heads/main"));
        assert!(!ok("https://objects.githubusercontent.com/x"));
    }
}
