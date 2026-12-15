//! Atomic writes into a skill directory root (the SSOT, or an app's skills dir).
//!
//! Every write is two steps:
//! - [`stage`] copies the source into a hidden sibling under the root. A
//!   [`StagedDir`] that is dropped without being committed is removed, so a
//!   failed copy leaves nothing behind.
//! - [`commit`] renames the staged copy into place. An existing destination is
//!   moved aside first and only deleted once the caller's follow-up step (for
//!   example the database write) succeeds; if that step fails, it is moved back.
//!
//! Both siblings are named `.<name>.cc-switch-<staging|old>-<pid>-<nanos>`,
//! with the skill name in base64url, so [`sweep_leftovers`] can tell them from
//! the user's own hidden directories and put a set-aside skill back under its
//! exact name.

use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Name fragment of staging directories, so recovery can sweep leftovers.
const STAGING_MARKER: &str = ".cc-switch-staging-";
/// Name fragment of a directory moved aside by [`commit`].
const ASIDE_MARKER: &str = ".cc-switch-old-";
/// Markers of the first version (`.<sanitized name>.old-<pid>-<nanos>`), still
/// swept when the suffix is exactly what that version wrote.
const LEGACY_STAGING_MARKER: &str = ".staging-";
const LEGACY_ASIDE_MARKER: &str = ".old-";
/// Longest skill name (in bytes) kept in a sibling's name. Base64 makes it a
/// third longer; with the marker and suffix the entry stays under the usual
/// 255-byte limit. Longer names are left out, and the sweep does not restore
/// such a directory.
const MAX_ENCODED_NAME_BYTES: usize = 150;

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

/// The skill name as it appears in a sibling's name: base64url, so any name
/// (spaces, CJK, ...) comes back exactly. Empty when the name is unknown or too
/// long; the sweep leaves such a set-aside directory alone.
fn encode_name(name: Option<&str>) -> String {
    match name {
        Some(name) if name.len() <= MAX_ENCODED_NAME_BYTES => URL_SAFE_NO_PAD.encode(name),
        _ => String::new(),
    }
}

fn decode_name(encoded: &str) -> Option<String> {
    let name = String::from_utf8(URL_SAFE_NO_PAD.decode(encoded).ok()?).ok()?;
    is_plain_dir_name(&name).then_some(name)
}

/// One normal path component, so joining it to the root stays in the root.
fn is_plain_dir_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    !name.contains('\0')
        && matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(part)), None) if part == name
        )
}

fn sibling(root: &Path, name: Option<&str>, marker: &str) -> PathBuf {
    root.join(format!(
        ".{}{marker}{}-{}",
        encode_name(name),
        std::process::id(),
        nonce()
    ))
}

/// A new name for moving `name` aside under `root`: if a crash strands the
/// directory there, [`sweep_leftovers`] puts it back under `name`.
pub(crate) fn aside_path(root: &Path, name: &str) -> PathBuf {
    sibling(root, Some(name), ASIDE_MARKER)
}

/// A new staging name for `name` under `root`, which [`sweep_leftovers`]
/// deletes.
pub(crate) fn staging_path(root: &Path, name: &str) -> PathBuf {
    sibling(root, Some(name), STAGING_MARKER)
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
        path: sibling(root, Some(name), STAGING_MARKER),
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
    let name = dest.file_name().and_then(|n| n.to_str());

    let previous = if exists_or_link(dest) {
        let aside = sibling(root, name, ASIDE_MARKER);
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

/// `<pid>-<nanos>` as [`sibling`] writes it: a pid that fits `u32` and a
/// nanosecond timestamp (18+ digits), so date-like suffixes such as `2025-06`
/// are not taken for one. Returns the timestamp.
fn parse_swap_suffix(suffix: &str) -> Option<u128> {
    let (pid, nanos) = suffix.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(pid) || pid.parse::<u32>().is_err() || !digits(nanos) || nanos.len() < 18 {
        return None;
    }
    nanos.parse().ok()
}

/// `.<name part><marker><pid>-<nanos>` -> (name part, nanos).
fn split_swap_name<'a>(entry_name: &'a str, marker: &str) -> Option<(&'a str, u128)> {
    let rest = entry_name.strip_prefix('.')?;
    let idx = rest.rfind(marker)?;
    let nanos = parse_swap_suffix(&rest[idx + marker.len()..])?;
    Some((&rest[..idx], nanos))
}

enum Leftover {
    /// A staging copy; the source was untouched, so it can go.
    Staging,
    /// A set-aside directory: the skill it belongs to (when known exactly)
    /// and when it was moved aside.
    Aside { skill: Option<String>, nanos: u128 },
}

fn classify(entry_name: &str) -> Option<Leftover> {
    if split_swap_name(entry_name, STAGING_MARKER).is_some()
        || split_swap_name(entry_name, LEGACY_STAGING_MARKER).is_some()
    {
        return Some(Leftover::Staging);
    }
    if let Some((encoded, nanos)) = split_swap_name(entry_name, ASIDE_MARKER) {
        return Some(Leftover::Aside {
            skill: decode_name(encoded),
            nanos,
        });
    }
    // The first version stored a sanitized name: other characters became '-'
    // and a name with none left became "skill". Only a name it could not have
    // changed is known exactly.
    let (sanitized, nanos) = split_swap_name(entry_name, LEGACY_ASIDE_MARKER)?;
    let unchanged = sanitized != "skill"
        && sanitized
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.');
    Some(Leftover::Aside {
        skill: Some(sanitized.to_string()).filter(|name| unchanged && is_plain_dir_name(name)),
        nanos,
    })
}

/// Clean up after a crash under `root`. Only directories named the way
/// [`sibling`] names them are touched.
///
/// - Staging copies are deleted (the source is untouched while staging).
/// - A set-aside directory may be the only copy when the crash hit between
///   moving it aside and renaming the new copy in. If its skill is missing it
///   is moved back; otherwise it is a stale previous version and deleted.
///   When the skill's exact name cannot be recovered from the directory name,
///   it is left alone and logged.
pub(crate) fn sweep_leftovers(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut asides: std::collections::BTreeMap<String, Vec<(u128, PathBuf)>> = Default::default();
    for entry in entries.flatten() {
        let Some(leftover) = entry.file_name().to_str().and_then(classify) else {
            continue;
        };
        match leftover {
            Leftover::Staging => {
                if let Err(e) = remove_any(&entry.path()) {
                    log::warn!("Failed to sweep {}: {e}", entry.path().display());
                }
            }
            Leftover::Aside {
                skill: Some(skill),
                nanos,
            } => asides.entry(skill).or_default().push((nanos, entry.path())),
            Leftover::Aside { skill: None, .. } => log::warn!(
                "Left {} in place: it was set aside by an interrupted skill update, \
                 but its skill's name cannot be recovered. If a skill is missing, \
                 rename this directory back to it.",
                entry.path().display()
            ),
        }
    }
    for (skill, mut dirs) in asides {
        // Newest first.
        dirs.sort_by_key(|(nanos, _)| std::cmp::Reverse(*nanos));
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

    fn entries(root: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn sweep_restores_an_aside_that_is_the_only_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        // Crash after moving `s` aside but before the new copy was renamed in.
        write(&aside_path(root, "s"), "only copy");
        write(&staging_path(root, "s"), "half new");
        // `t` was replaced successfully; its aside is stale.
        write(&root.join("t"), "new");
        write(&aside_path(root, "t"), "old");

        sweep_leftovers(root);

        assert_eq!(
            fs::read_to_string(root.join("s/SKILL.md")).unwrap(),
            "only copy"
        );
        assert_eq!(fs::read_to_string(root.join("t/SKILL.md")).unwrap(), "new");
        assert_eq!(entries(root), ["s", "t"]);
    }

    /// CCS-246 follow-up: the user's own hidden directories, including
    /// date-like names, are not taken for swap leftovers.
    #[test]
    fn sweep_leaves_dot_directories_it_did_not_create() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let own = [
            ".notes.old-draft",
            ".cache.staging-area",
            ".x.old-1-",
            ".my-skill.old-2025-06",
            ".x.staging-2024-12",
            ".notes.old-2025-06-01",
            // A seconds timestamp, and a "pid" that does not fit u32.
            ".notes.old-1-1734000000",
            ".notes.old-99999999999-1734000000000000000",
            ".notes.cc-switch-old-2025-06",
            ".x.cc-switch-staging-2024-12",
        ];
        for dir in own {
            write(&root.join(dir), "user data");
        }
        write(&root.join("notes"), "current");

        sweep_leftovers(root);

        for dir in own {
            assert!(root.join(dir).join("SKILL.md").exists(), "{dir}");
        }
        assert!(!root.join("x").exists());
        assert!(!root.join("my-skill").exists());
        assert_eq!(
            fs::read_to_string(root.join("notes/SKILL.md")).unwrap(),
            "current"
        );
    }

    /// CCS-246 follow-up: a skill set aside under a name with spaces or
    /// non-ASCII characters is put back under that exact name, and a skill
    /// whose name only looks like it is not touched.
    #[test]
    fn sweep_restores_any_skill_name_exactly() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(&root.join("My-Skill"), "another skill");
        write(&root.join("skill"), "another skill");
        for name in ["My Skill", "代码审查", "a.b_c-d"] {
            write(&aside_path(root, name), name);
        }

        sweep_leftovers(root);

        for name in ["My Skill", "代码审查", "a.b_c-d"] {
            assert_eq!(
                fs::read_to_string(root.join(name).join("SKILL.md")).unwrap(),
                name
            );
        }
        for other in ["My-Skill", "skill"] {
            assert_eq!(
                fs::read_to_string(root.join(other).join("SKILL.md")).unwrap(),
                "another skill"
            );
        }
        assert_eq!(
            entries(root),
            ["My Skill", "My-Skill", "a.b_c-d", "skill", "代码审查"]
        );
    }

    /// Directories left by the first version are swept only when the name it
    /// stored is known to be the skill's exact name.
    #[test]
    fn sweep_leaves_first_version_asides_whose_name_may_have_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let nanos = "1734000000123456789";
        // "My Skill" and "代码审查" were stored as "My-Skill" and "skill".
        write(&root.join("My-Skill"), "another skill");
        let ambiguous = [
            format!(".My-Skill.old-42-{nanos}"),
            format!(".skill.old-42-{nanos}"),
        ];
        for dir in &ambiguous {
            write(&root.join(dir), "only copy");
        }
        write(&root.join(format!(".plain.old-42-{nanos}")), "plain");
        write(&root.join(format!(".x.staging-42-{nanos}")), "half new");

        sweep_leftovers(root);

        for dir in &ambiguous {
            assert!(root.join(dir).join("SKILL.md").exists(), "{dir}");
        }
        assert_eq!(
            fs::read_to_string(root.join("My-Skill/SKILL.md")).unwrap(),
            "another skill"
        );
        assert!(!root.join("skill").exists());
        assert_eq!(
            fs::read_to_string(root.join("plain/SKILL.md")).unwrap(),
            "plain"
        );
        assert!(!root.join(format!(".x.staging-42-{nanos}")).exists());
    }

    #[test]
    fn sweep_leaves_asides_whose_name_is_unknown_or_unsafe() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        // Too long to keep in the name.
        let long = "s".repeat(MAX_ENCODED_NAME_BYTES + 1);
        let unknown = aside_path(&root, &long);
        write(&unknown, "only copy");
        // Names that would leave the root.
        let unsafe_dirs: Vec<PathBuf> = ["../escaped", "a/b", "..", ""]
            .iter()
            .map(|name| {
                root.join(format!(
                    ".{}{ASIDE_MARKER}1-1734000000123456789",
                    URL_SAFE_NO_PAD.encode(name)
                ))
            })
            .collect();
        for dir in &unsafe_dirs {
            write(dir, "data");
        }

        sweep_leftovers(&root);

        assert!(unknown.join("SKILL.md").exists());
        assert!(!root.join(&long).exists());
        for dir in &unsafe_dirs {
            assert!(dir.join("SKILL.md").exists(), "{}", dir.display());
        }
        assert!(!tmp.path().join("escaped").exists());
        assert!(!root.join("a").exists());
    }

    #[test]
    fn a_long_skill_name_still_swaps() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        let root = tmp.path().join("root");
        let name = "s".repeat(200);
        write(&src, "new");
        write(&root.join(&name), "old");
        replace(&src, &root.join(&name)).unwrap();
        assert_eq!(
            fs::read_to_string(root.join(&name).join("SKILL.md")).unwrap(),
            "new"
        );
        assert_eq!(entries(&root), [name]);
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
