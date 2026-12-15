//! Atomic writes into a skill directory root (the SSOT, or an app's skills dir).
//!
//! Every write is two steps:
//! - [`stage`] copies the source into a hidden sibling under the root. A
//!   [`StagedDir`] that is dropped without being committed is removed, so a
//!   failed copy leaves nothing behind.
//! - [`commit`] renames the staged copy into place. An existing destination is
//!   moved aside first and only deleted once the caller's follow-up step (for
//!   example the database write) succeeds; if that step fails, it is moved back.

use anyhow::{anyhow, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Name fragment of staging directories, so recovery can sweep leftovers.
pub(crate) const STAGING_MARKER: &str = ".staging-";

/// A staged copy that is removed on drop unless committed.
#[derive(Debug)]
pub(crate) struct StagedDir {
    path: PathBuf,
}

impl StagedDir {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    fn disarm(mut self) -> PathBuf {
        std::mem::take(&mut self.path)
    }
}

impl Drop for StagedDir {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            if let Err(e) = fs::remove_dir_all(&self.path) {
                if self.path.exists() {
                    log::warn!(
                        "Failed to remove staged skill dir {}: {e}",
                        self.path.display()
                    );
                }
            }
        }
    }
}

fn nonce() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn safe_segment(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' => c,
            _ => '-',
        })
        .collect();
    if s.trim_matches('-').is_empty() {
        "skill".to_string()
    } else {
        s
    }
}

fn sibling(root: &Path, name: &str, kind: &str) -> PathBuf {
    root.join(format!(
        ".{}{kind}{}-{}",
        safe_segment(name),
        std::process::id(),
        nonce()
    ))
}

#[cfg(test)]
pub(crate) mod fault {
    //! Test-only fault injection: make the next copy of a named skill fail
    //! after it has written part of its files.
    use std::sync::Mutex;

    static FAIL_COPY_OF: Mutex<Option<String>> = Mutex::new(None);

    pub(crate) fn fail_next_copy_of(name: &str) {
        *FAIL_COPY_OF.lock().unwrap() = Some(name.to_string());
    }

    pub(crate) fn clear() {
        *FAIL_COPY_OF.lock().unwrap() = None;
    }

    pub(super) fn take_if(name: &str) -> bool {
        let mut guard = FAIL_COPY_OF.lock().unwrap();
        if guard.as_deref() == Some(name) {
            *guard = None;
            true
        } else {
            false
        }
    }
}

/// Recursive copy of a directory tree (files and directories).
pub(crate) fn copy_tree(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let dest_path = dest.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &dest_path)?;
        } else {
            fs::copy(&path, &dest_path)?;
        }
    }
    Ok(())
}

/// Copy `source` into a hidden staging sibling under `root`, named after `name`.
pub(crate) fn stage(source: &Path, root: &Path, name: &str) -> Result<StagedDir> {
    fs::create_dir_all(root)?;
    let staged = StagedDir {
        path: sibling(root, name, STAGING_MARKER),
    };
    copy_tree(source, &staged.path)
        .with_context(|| format!("failed to stage skill {name} from {}", source.display()))?;
    #[cfg(test)]
    if fault::take_if(name) {
        return Err(anyhow!("injected copy failure for {name}"));
    }
    Ok(staged)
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

fn exists_or_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Swap `staged` into `dest`, then run `then`. If `then` fails, `dest` is put
/// back the way it was (the previous directory, or nothing) and the error is
/// returned. The previous directory is deleted only after `then` succeeds.
pub(crate) fn commit<T>(
    staged: StagedDir,
    dest: &Path,
    then: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let root = dest
        .parent()
        .ok_or_else(|| anyhow!("Invalid skill destination: {}", dest.display()))?;
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let previous = if exists_or_link(dest) {
        let aside = sibling(root, &name, ASIDE_MARKER);
        fs::rename(dest, &aside)
            .with_context(|| format!("failed to move {} aside", dest.display()))?;
        Some(aside)
    } else {
        None
    };

    if let Err(e) = fs::rename(staged.path(), dest) {
        if let Some(aside) = &previous {
            let _ = fs::rename(aside, dest);
        }
        return Err(anyhow!(
            "failed to move staged skill into {}: {e}",
            dest.display()
        ));
    }
    let _ = staged.disarm();

    match then() {
        Ok(value) => {
            if let Some(aside) = previous {
                if let Err(e) = remove_any(&aside) {
                    log::warn!(
                        "Failed to remove replaced skill dir {}: {e}",
                        aside.display()
                    );
                }
            }
            Ok(value)
        }
        Err(err) => {
            if let Err(e) = remove_any(dest) {
                log::warn!("Failed to roll back {}: {e}", dest.display());
            }
            if let Some(aside) = previous {
                if let Err(e) = fs::rename(&aside, dest) {
                    log::error!(
                        "Failed to restore {} from {}: {e}",
                        dest.display(),
                        aside.display()
                    );
                }
            }
            Err(err)
        }
    }
}

/// Stage `source` and swap it into `dest` (no follow-up step).
pub(crate) fn replace(source: &Path, dest: &Path) -> Result<()> {
    let root = dest
        .parent()
        .ok_or_else(|| anyhow!("Invalid skill destination: {}", dest.display()))?;
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let staged = stage(source, root, &name)?;
    commit(staged, dest, || Ok(()))
}

const ASIDE_MARKER: &str = ".old-";

/// `<pid>-<nonce>`, the suffix [`sibling`] gives its directories. App skills
/// directories are the user's, so only names with this suffix are swept.
fn is_swap_suffix(suffix: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    suffix
        .split_once('-')
        .is_some_and(|(pid, nonce)| digits(pid) && digits(nonce))
}

/// `.name.staging-<pid>-<nonce>`.
fn is_staging_leftover(entry_name: &str) -> bool {
    entry_name.starts_with('.')
        && entry_name
            .rfind(STAGING_MARKER)
            .is_some_and(|idx| is_swap_suffix(&entry_name[idx + STAGING_MARKER.len()..]))
}

/// `.name.old-<pid>-<nonce>` -> (`name`, sort key).
fn parse_aside(entry_name: &str) -> Option<(String, String)> {
    let rest = entry_name.strip_prefix('.')?;
    let idx = rest.rfind(ASIDE_MARKER)?;
    let (name, suffix) = rest.split_at(idx);
    let suffix = &suffix[ASIDE_MARKER.len()..];
    if name.is_empty() || !is_swap_suffix(suffix) {
        return None;
    }
    Some((name.to_string(), suffix.to_string()))
}

/// Clean up after a crash under `root`.
///
/// - Staging copies are deleted (the source is untouched while staging).
/// - A set-aside `.name.old-*` directory may be the only copy when the crash
///   hit between moving it aside and renaming the new copy in. If `name` is
///   missing it is moved back; otherwise it is a stale previous version and
///   deleted.
pub(crate) fn sweep_leftovers(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut asides: std::collections::BTreeMap<String, Vec<(String, PathBuf)>> = Default::default();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with('.') {
            continue;
        }
        if is_staging_leftover(&name) {
            if let Err(e) = remove_any(&entry.path()) {
                log::warn!("Failed to sweep {}: {e}", entry.path().display());
            }
        } else if let Some((skill, key)) = parse_aside(&name) {
            asides.entry(skill).or_default().push((key, entry.path()));
        }
    }
    for (skill, mut dirs) in asides {
        // Newest first: the suffix is `<pid>-<nanos>`; compare by the nanos.
        dirs.sort_by_key(|(key, _)| {
            std::cmp::Reverse(
                key.rsplit('-')
                    .next()
                    .and_then(|n| n.parse::<u128>().ok())
                    .unwrap_or(0),
            )
        });
        let target = root.join(&skill);
        for (_, path) in dirs {
            if !exists_or_link(&target) {
                match fs::rename(&path, &target) {
                    Ok(()) => {
                        log::warn!(
                            "Restored {} from interrupted swap {}",
                            target.display(),
                            path.display()
                        );
                        continue;
                    }
                    Err(e) => {
                        log::error!(
                            "Failed to restore {} from {}: {e}",
                            target.display(),
                            path.display()
                        );
                        continue;
                    }
                }
            }
            if let Err(e) = remove_any(&path) {
                log::warn!("Failed to sweep {}: {e}", path.display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, body: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("SKILL.md"), body).unwrap();
    }

    #[test]
    fn failed_follow_up_restores_the_previous_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        let root = tmp.path().join("root");
        write(&src, "new");
        write(&root.join("s"), "old");

        let staged = stage(&src, &root, "s").unwrap();
        let err = commit(staged, &root.join("s"), || -> Result<()> {
            Err(anyhow!("db failed"))
        });
        assert!(err.is_err());
        assert_eq!(fs::read_to_string(root.join("s/SKILL.md")).unwrap(), "old");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1, "no leftovers");
    }

    #[test]
    fn failed_follow_up_on_a_new_directory_leaves_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        let root = tmp.path().join("root");
        write(&src, "new");
        let staged = stage(&src, &root, "s").unwrap();
        assert!(commit(staged, &root.join("s"), || -> Result<()> {
            Err(anyhow!("x"))
        })
        .is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }

    #[test]
    fn sweep_restores_an_aside_that_is_the_only_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        // Crash after moving `s` aside but before the new copy was renamed in.
        write(&root.join(".s.old-1-100"), "only copy");
        write(&root.join(".s.staging-1-101"), "half new");
        // `t` was replaced successfully; its aside is stale.
        write(&root.join("t"), "new");
        write(&root.join(".t.old-1-200"), "old");

        sweep_leftovers(root);

        assert_eq!(
            fs::read_to_string(root.join("s/SKILL.md")).unwrap(),
            "only copy"
        );
        assert_eq!(fs::read_to_string(root.join("t/SKILL.md")).unwrap(), "new");
        let mut names: Vec<String> = fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names, vec!["s".to_string(), "t".to_string()]);
    }

    #[test]
    fn sweep_leaves_dot_directories_it_did_not_create() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for own in [".notes.old-draft", ".cache.staging-area", ".x.old-1-"] {
            write(&root.join(own), "user data");
        }
        write(&root.join("notes"), "current");

        sweep_leftovers(root);

        for own in [".notes.old-draft", ".cache.staging-area", ".x.old-1-"] {
            assert!(root.join(own).join("SKILL.md").exists(), "{own}");
        }
        assert!(!root.join("x").exists());
    }

    #[test]
    fn dropped_stage_is_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        let root = tmp.path().join("root");
        write(&src, "new");
        let staged = stage(&src, &root, "s").unwrap();
        assert!(staged.path().exists());
        drop(staged);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }
}
