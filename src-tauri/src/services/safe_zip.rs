//! Shared, hardened ZIP extraction (SEC-01).
//!
//! Every place that unpacks an archive we did not create ourselves (skill
//! downloads from GitHub, local skill ZIP imports, the WebDAV/S3 `skills.zip`
//! sync artifact) goes through [`safe_extract_zip`]. It:
//!
//! - accepts only entries whose `enclosed_name()` is valid and rejects
//!   absolute paths and `..` traversal with an error;
//! - optionally strips a top-level directory;
//! - caps the entry count and the total uncompressed size, both on the
//!   sizes the archive declares (checked before anything is written) and on
//!   the bytes actually inflated (so a lying header cannot get past it);
//! - never creates real symlinks: symlink entries are resolved by copying
//!   their target, and a target that resolves outside `dest` is an error.

use std::fmt;
use std::fs;
use std::io::{Read, Seek};
use std::path::{Component, Path, PathBuf};

/// Limits applied by [`safe_extract_zip`].
#[derive(Debug, Clone, Copy)]
pub struct ZipLimits {
    /// Maximum number of entries in the archive.
    pub max_entries: usize,
    /// Maximum total uncompressed size of all regular files.
    pub max_total_bytes: u64,
}

/// Limits for skill archives (GitHub downloads and local ZIP imports).
pub const SKILL_ZIP_LIMITS: ZipLimits = ZipLimits {
    max_entries: 20_000,
    max_total_bytes: 500 * 1024 * 1024,
};

/// Maximum length of a symlink target we are willing to read.
const MAX_SYMLINK_TARGET_LEN: u64 = 4096;

#[derive(Debug)]
pub enum ZipExtractError {
    TooManyEntries { count: usize, limit: usize },
    TooLarge { limit: u64 },
    UnsafePath(String),
    SymlinkEscape { link: String, target: String },
    Zip(zip::result::ZipError),
    Io(std::io::Error),
}

impl fmt::Display for ZipExtractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyEntries { count, limit } => {
                write!(f, "Archive has too many entries: {count} (limit {limit})")
            }
            Self::TooLarge { limit } => write!(f, "Archive expands beyond {limit} bytes"),
            Self::UnsafePath(p) => write!(f, "Unsafe path in archive: {p}"),
            Self::SymlinkEscape { link, target } => write!(
                f,
                "Symlink in archive points outside the destination: {link} -> {target}"
            ),
            Self::Zip(e) => write!(f, "Invalid archive: {e}"),
            Self::Io(e) => write!(f, "I/O error while extracting archive: {e}"),
        }
    }
}

impl std::error::Error for ZipExtractError {}

impl From<std::io::Error> for ZipExtractError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<zip::result::ZipError> for ZipExtractError {
    fn from(e: zip::result::ZipError) -> Self {
        Self::Zip(e)
    }
}

/// Extract `archive` into `dest`. See the module docs for the guarantees.
pub fn safe_extract_zip<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    dest: &Path,
    strip_root: Option<&str>,
    limits: ZipLimits,
) -> Result<(), ZipExtractError> {
    if archive.len() > limits.max_entries {
        return Err(ZipExtractError::TooManyEntries {
            count: archive.len(),
            limit: limits.max_entries,
        });
    }

    // Pass 1: validate every name and the declared sizes before writing
    // anything, so a crafted archive fails without touching the disk.
    let mut declared: u64 = 0;
    for i in 0..archive.len() {
        let file = archive.by_index_raw(i)?;
        entry_relative_path(&file, strip_root)?;
        if !file.is_dir() && !file.is_symlink() {
            declared = declared.saturating_add(file.size());
            if declared > limits.max_total_bytes {
                return Err(ZipExtractError::TooLarge {
                    limit: limits.max_total_bytes,
                });
            }
        }
    }

    fs::create_dir_all(dest)?;
    let mut symlinks: Vec<(PathBuf, PathBuf, String)> = Vec::new();
    let mut total: u64 = 0;

    // Pass 2: extract, counting the bytes actually inflated.
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let Some(relative) = entry_relative_path(&file, strip_root)? else {
            continue;
        };
        let outpath = dest.join(&relative);

        if file.is_symlink() {
            let mut target = String::new();
            (&mut file)
                .take(MAX_SYMLINK_TARGET_LEN)
                .read_to_string(&mut target)?;
            let target = target.trim().to_string();
            if !symlink_target_stays_inside(&relative, &target) {
                return Err(ZipExtractError::SymlinkEscape {
                    link: relative.display().to_string(),
                    target,
                });
            }
            symlinks.push((outpath, relative, target));
        } else if file.is_dir() {
            fs::create_dir_all(&outpath)?;
        } else {
            if let Some(parent) = outpath.parent() {
                fs::create_dir_all(parent)?;
            }
            let remaining = limits.max_total_bytes.saturating_sub(total);
            let mut outfile = fs::File::create(&outpath)?;
            let written = std::io::copy(&mut (&mut file).take(remaining + 1), &mut outfile)?;
            total += written;
            if total > limits.max_total_bytes {
                drop(outfile);
                // Best effort: the caller discards `dest` on error anyway.
                if let Err(e) = fs::remove_file(&outpath) {
                    log::debug!("Failed to remove partial file {}: {e}", outpath.display());
                }
                return Err(ZipExtractError::TooLarge {
                    limit: limits.max_total_bytes,
                });
            }
        }
    }

    resolve_symlinks(dest, &symlinks)
}

/// The entry's path relative to `dest`, `None` if it should be skipped
/// (outside `strip_root`, or the root itself). Unsafe names are errors.
fn entry_relative_path<R: Read>(
    file: &zip::read::ZipFile<'_, R>,
    strip_root: Option<&str>,
) -> Result<Option<PathBuf>, ZipExtractError> {
    let raw_name = file.name().map(|n| n.to_string()).unwrap_or_default();
    // Reject absolute names outright (newer zip versions would silently
    // re-root them under the destination instead).
    let is_absolute = raw_name.starts_with('/')
        || raw_name.starts_with('\\')
        || raw_name.as_bytes().get(1) == Some(&b':');
    if is_absolute {
        return Err(ZipExtractError::UnsafePath(raw_name));
    }
    let Some(enclosed) = file.enclosed_name() else {
        return Err(ZipExtractError::UnsafePath(raw_name));
    };
    let relative = match strip_root {
        Some(root) if !root.is_empty() => match enclosed.strip_prefix(root) {
            Ok(rest) => rest.to_path_buf(),
            Err(_) => return Ok(None),
        },
        _ => enclosed,
    };
    if relative.as_os_str().is_empty() {
        return Ok(None);
    }
    Ok(Some(relative))
}

/// Lexically check that `target`, interpreted relative to the directory of
/// `link_rel` (itself relative to the extraction root), stays inside the root.
fn symlink_target_stays_inside(link_rel: &Path, target: &str) -> bool {
    if target.is_empty() {
        return false;
    }
    let target_path = Path::new(target);
    if target_path.is_absolute()
        || target.starts_with('/')
        || target.starts_with('\\')
        || target.as_bytes().get(1) == Some(&b':')
    {
        return false;
    }
    let mut depth: i64 = 0;
    if let Some(parent) = link_rel.parent() {
        for c in parent.components() {
            if let Component::Normal(_) = c {
                depth += 1;
            }
        }
    }
    for c in Path::new(&target.replace('\\', "/")).components() {
        match c {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

/// Replace each recorded symlink with a copy of its target.
fn resolve_symlinks(
    dest: &Path,
    symlinks: &[(PathBuf, PathBuf, String)],
) -> Result<(), ZipExtractError> {
    // macOS: /tmp -> /private/tmp, keep both sides canonical.
    let canonical_base = dest.canonicalize()?;

    for (link_path, link_rel, target) in symlinks {
        let parent = link_path.parent().unwrap_or(dest);
        // The link's directory may hold no regular file; create it so the
        // relative target can be resolved from there.
        fs::create_dir_all(parent)?;
        let resolved = match parent.join(target).canonicalize() {
            Ok(p) => p,
            Err(_) => {
                // Dangling link inside the archive: nothing to copy.
                log::warn!(
                    "Symlink target does not exist, skipping: {} -> {target}",
                    link_rel.display()
                );
                continue;
            }
        };

        // Defence in depth: the lexical check already passed, but a target
        // could still resolve through a pre-existing link in `dest`.
        if !resolved.starts_with(&canonical_base) {
            return Err(ZipExtractError::SymlinkEscape {
                link: link_rel.display().to_string(),
                target: target.clone(),
            });
        }

        // A link to one of its own ancestors (e.g. `a/loop -> ..`) would
        // recurse forever when copied; it stays inside `dest`, so skip it.
        let link_abs = parent
            .canonicalize()
            .map(|p| p.join(link_path.file_name().unwrap_or_default()))
            .unwrap_or_else(|_| link_path.clone());
        if resolved.is_dir() && link_abs.starts_with(&resolved) {
            log::warn!(
                "Symlink points at its own ancestor, skipping: {} -> {target}",
                link_rel.display()
            );
            continue;
        }

        if resolved.is_dir() {
            copy_dir_recursive(&resolved, link_path)?;
        } else if resolved.is_file() {
            if let Some(parent) = link_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&resolved, link_path)?;
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dest: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let dest_path = dest.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &dest_path)?;
        } else {
            fs::copy(&path, &dest_path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn build_zip(entries: &[(&str, &[u8])]) -> zip::ZipArchive<std::io::Cursor<Vec<u8>>> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts: zip::write::SimpleFileOptions = Default::default();
            for (name, data) in entries {
                w.start_file(*name, opts).unwrap();
                w.write_all(data).unwrap();
            }
            w.finish().unwrap();
        }
        buf.set_position(0);
        zip::ZipArchive::new(buf).unwrap()
    }

    fn build_zip_with<F: FnOnce(&mut zip::ZipWriter<&mut std::io::Cursor<Vec<u8>>>)>(
        f: F,
    ) -> zip::ZipArchive<std::io::Cursor<Vec<u8>>> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            f(&mut w);
            w.finish().unwrap();
        }
        buf.set_position(0);
        zip::ZipArchive::new(buf).unwrap()
    }

    /// Every file under `outer`, relative to it, excluding `dest` itself.
    fn files_outside_dest(outer: &Path, dest: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for entry in walk(outer) {
            if !entry.starts_with(dest) {
                found.push(entry);
            }
        }
        found
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                out.push(p.clone());
                if p.is_dir() {
                    out.extend(walk(&p));
                }
            }
        }
        out
    }

    #[test]
    fn rejects_parent_traversal_and_writes_nothing() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut ar = build_zip(&[("root/ok.txt", b"ok"), ("root/../../evil.txt", b"x")]);
        let err = safe_extract_zip(&mut ar, &dest, Some("root"), SKILL_ZIP_LIMITS).unwrap_err();
        assert!(matches!(err, ZipExtractError::UnsafePath(_)), "{err}");
        assert!(!outer.path().join("evil.txt").exists());
        // Names are validated before anything is written.
        assert!(!dest.exists());
    }

    #[test]
    fn rejects_absolute_path() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut ar = build_zip(&[("/etc/evil", b"x")]);
        let err = safe_extract_zip(&mut ar, &dest, None, SKILL_ZIP_LIMITS).unwrap_err();
        assert!(matches!(err, ZipExtractError::UnsafePath(_)), "{err}");
        assert!(files_outside_dest(outer.path(), &dest).is_empty());
    }

    #[test]
    fn strips_root_and_extracts() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut ar = build_zip(&[("repo-main/a/SKILL.md", b"hi"), ("other/x", b"skip")]);
        safe_extract_zip(&mut ar, &dest, Some("repo-main"), SKILL_ZIP_LIMITS).unwrap();
        assert_eq!(fs::read(dest.join("a/SKILL.md")).unwrap(), b"hi");
        assert!(!dest.join("other").exists());
    }

    #[test]
    fn symlink_escaping_dest_is_rejected() {
        let outer = tempfile::tempdir().unwrap();
        fs::write(outer.path().join("secret"), b"top-secret").unwrap();
        let dest = outer.path().join("dest");
        let mut ar = build_zip_with(|w| {
            let opts: zip::write::SimpleFileOptions = Default::default();
            w.add_symlink("link", "../secret", opts).unwrap();
        });
        let err = safe_extract_zip(&mut ar, &dest, None, SKILL_ZIP_LIMITS).unwrap_err();
        assert!(
            matches!(err, ZipExtractError::SymlinkEscape { .. }),
            "{err}"
        );
        assert!(!dest.join("link").exists());
        assert_eq!(
            files_outside_dest(outer.path(), &dest),
            vec![outer.path().join("secret")]
        );
    }

    #[test]
    fn absolute_symlink_target_is_rejected() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut ar = build_zip_with(|w| {
            let opts: zip::write::SimpleFileOptions = Default::default();
            w.start_file("a/f.txt", opts).unwrap();
            w.write_all(b"x").unwrap();
            w.add_symlink("a/passwd", "/etc/passwd", opts).unwrap();
        });
        let err = safe_extract_zip(&mut ar, &dest, None, SKILL_ZIP_LIMITS).unwrap_err();
        assert!(
            matches!(err, ZipExtractError::SymlinkEscape { .. }),
            "{err}"
        );
        assert!(!dest.join("a/passwd").exists());
    }

    #[test]
    fn symlink_escaping_stripped_root_is_rejected() {
        // `repo-main/a/link -> ../../outside` stays inside the archive but
        // leaves the stripped root, i.e. `dest`.
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut ar = build_zip_with(|w| {
            let opts: zip::write::SimpleFileOptions = Default::default();
            w.add_symlink("repo-main/a/link", "../../outside", opts)
                .unwrap();
        });
        let err = safe_extract_zip(&mut ar, &dest, Some("repo-main"), SKILL_ZIP_LIMITS);
        assert!(matches!(err, Err(ZipExtractError::SymlinkEscape { .. })));
    }

    #[test]
    fn symlink_inside_dest_is_materialised_as_copy() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut ar = build_zip_with(|w| {
            let opts: zip::write::SimpleFileOptions = Default::default();
            w.start_file("shared/README.md", opts).unwrap();
            w.write_all(b"shared").unwrap();
            w.add_symlink("skill/README.md", "../shared/README.md", opts)
                .unwrap();
        });
        safe_extract_zip(&mut ar, &dest, None, SKILL_ZIP_LIMITS).unwrap();
        let copied = dest.join("skill/README.md");
        assert_eq!(fs::read(&copied).unwrap(), b"shared");
        assert!(!fs::symlink_metadata(&copied)
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[test]
    fn self_referencing_symlink_does_not_recurse() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut ar = build_zip_with(|w| {
            let opts: zip::write::SimpleFileOptions = Default::default();
            w.start_file("a/f.txt", opts).unwrap();
            w.write_all(b"x").unwrap();
            w.add_symlink("a/loop", "..", opts).unwrap();
        });
        safe_extract_zip(&mut ar, &dest, None, SKILL_ZIP_LIMITS).unwrap();
        assert!(dest.join("a/f.txt").exists());
    }

    #[test]
    fn zip_bomb_by_entry_count_is_rejected() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let names: Vec<String> = (0..11).map(|i| format!("f{i}.txt")).collect();
        let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let mut ar = build_zip(&entries);
        let limits = ZipLimits {
            max_entries: 10,
            max_total_bytes: 1024,
        };
        let err = safe_extract_zip(&mut ar, &dest, None, limits).unwrap_err();
        assert!(
            matches!(
                err,
                ZipExtractError::TooManyEntries {
                    count: 11,
                    limit: 10
                }
            ),
            "{err}"
        );
        assert!(!dest.exists(), "nothing may be written");
    }

    #[test]
    fn default_skill_limits_reject_entry_count_bomb() {
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let mut ar = build_zip_with(|w| {
            let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for i in 0..=SKILL_ZIP_LIMITS.max_entries {
                w.start_file(format!("{i}"), opts).unwrap();
            }
        });
        let err = safe_extract_zip(&mut ar, &dest, None, SKILL_ZIP_LIMITS).unwrap_err();
        assert!(
            matches!(err, ZipExtractError::TooManyEntries { .. }),
            "{err}"
        );
        assert!(!dest.exists());
    }

    #[test]
    fn zip_bomb_by_declared_size_is_rejected_before_writing() {
        // 4 MiB of zeros deflates to a few KiB: a classic compression bomb.
        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let zeros = vec![0u8; 4 * 1024 * 1024];
        let mut ar = build_zip_with(|w| {
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            w.start_file("small.txt", opts).unwrap();
            w.write_all(b"ok").unwrap();
            w.start_file("bomb.bin", opts).unwrap();
            w.write_all(&zeros).unwrap();
        });
        let limits = ZipLimits {
            max_entries: 100,
            max_total_bytes: 1024 * 1024,
        };
        let err = safe_extract_zip(&mut ar, &dest, None, limits).unwrap_err();
        assert!(matches!(err, ZipExtractError::TooLarge { .. }), "{err}");
        assert!(
            !dest.exists(),
            "declared sizes are checked before any write"
        );
    }

    #[test]
    fn zip_bomb_with_lying_header_is_capped_while_inflating() {
        // Build a bomb, then patch the central directory and local header so
        // it declares a tiny uncompressed size. The streaming cap must still
        // stop it.
        let zeros = vec![0u8; 2 * 1024 * 1024];
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            w.start_file("bomb.bin", opts).unwrap();
            w.write_all(&zeros).unwrap();
            w.finish().unwrap();
        }
        let mut bytes = buf.into_inner();
        let real = (zeros.len() as u32).to_le_bytes();
        let fake = 10u32.to_le_bytes();
        let mut patched = 0;
        let mut i = 0;
        while i + 4 <= bytes.len() {
            if bytes[i..i + 4] == real {
                bytes[i..i + 4].copy_from_slice(&fake);
                patched += 1;
            }
            i += 1;
        }
        assert!(patched >= 1, "uncompressed size field not found");

        let outer = tempfile::tempdir().unwrap();
        let dest = outer.path().join("dest");
        let limits = ZipLimits {
            max_entries: 100,
            max_total_bytes: 64 * 1024,
        };
        let mut ar = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let result = safe_extract_zip(&mut ar, &dest, None, limits);
        // The zip crate itself may also refuse the size mismatch; either way
        // extraction fails and nothing large lands on disk.
        assert!(result.is_err(), "lying bomb must not extract");
        let on_disk: u64 = walk(&dest)
            .iter()
            .filter_map(|p| fs::metadata(p).ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum();
        assert!(on_disk <= limits.max_total_bytes, "wrote {on_disk} bytes");
    }

    #[test]
    fn lexical_symlink_check() {
        assert!(symlink_target_stays_inside(Path::new("a/b/link"), "../x"));
        assert!(symlink_target_stays_inside(Path::new("a/link"), "../x"));
        assert!(!symlink_target_stays_inside(Path::new("link"), "../x"));
        assert!(!symlink_target_stays_inside(Path::new("a/link"), "../../x"));
        assert!(!symlink_target_stays_inside(
            Path::new("a/link"),
            "b/../../../x"
        ));
        assert!(!symlink_target_stays_inside(
            Path::new("a/link"),
            "/etc/passwd"
        ));
        assert!(!symlink_target_stays_inside(Path::new("a/link"), "C:\\x"));
        assert!(!symlink_target_stays_inside(Path::new("a/link"), ""));
        assert!(symlink_target_stays_inside(Path::new("a/link"), "./b/c"));
    }
}
