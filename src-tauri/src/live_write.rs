//! Live-config write guard shared by every CLI writer.
//!
//! - **Dry run (LIVE-F1)**: [`dry_run`] runs a closure with all file writes on the
//!   current thread captured in memory instead of reaching the disk, so the UI can
//!   preview exactly what a switch would write. Reads that go through [`read`] /
//!   [`read_to_string`] see the captured content, so multi-step writers (Codex
//!   `config.toml` + MCP projection) preview the same result they would produce.
//! - **Last-write ledger (LIVE-F2)**: after every real live write a private copy of
//!   the written bytes is kept under `<app config dir>/live-state/<key>/last` (0600).
//!   Comparing it with the file on disk tells whether something outside CC Switch
//!   edited the file since, and gives an exact diff to show.
//! - **Write journal (UX-F7)**: an in-memory, sequence-numbered list of the live files
//!   written recently and the pre-write snapshot of each, so the activity log can
//!   attach "restore to before this" data to a command.
//! - **Format checks (LIVE-F5)**: [`precheck_format`] refuses content that no longer
//!   parses when the previous file did, [`verify_written`] re-reads the file after
//!   the atomic rename and rolls back on a mismatch.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sha2::{Digest, Sha256};

use crate::error::AppError;

/// Captured writes: path → new bytes (`None` = the file would be deleted)
pub type CapturedWrites = BTreeMap<PathBuf, Option<Vec<u8>>>;

thread_local! {
    static CAPTURE: RefCell<Option<CapturedWrites>> = const { RefCell::new(None) };
}

/// Runs `f` with every file write on this thread captured instead of performed.
///
/// Only synchronous code may run inside: writes made on other threads are not
/// captured. Returns `f`'s result together with the captured writes.
pub fn dry_run<T>(f: impl FnOnce() -> T) -> (T, CapturedWrites) {
    struct Restore(Option<Option<CapturedWrites>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some(prev) = self.0.take() {
                CAPTURE.with(|c| *c.borrow_mut() = prev);
            }
        }
    }
    let prev = CAPTURE.with(|c| c.replace(Some(BTreeMap::new())));
    let mut restore = Restore(Some(prev));
    let out = f();
    let prev = restore.0.take().unwrap_or(None);
    let captured = CAPTURE.with(|c| c.replace(prev)).unwrap_or_default();
    (out, captured)
}

/// Whether writes on this thread are currently being captured by [`dry_run`]
pub fn is_capturing() -> bool {
    CAPTURE.with(|c| c.borrow().is_some())
}

/// Records a write when capturing; returns `true` when the caller must not write.
pub(crate) fn capture_write(path: &Path, data: &[u8]) -> bool {
    CAPTURE.with(|c| match c.borrow_mut().as_mut() {
        Some(map) => {
            map.insert(path.to_path_buf(), Some(data.to_vec()));
            true
        }
        None => false,
    })
}

/// Records a delete when capturing; returns `true` when the caller must not delete.
pub(crate) fn capture_delete(path: &Path) -> bool {
    CAPTURE.with(|c| match c.borrow_mut().as_mut() {
        Some(map) => {
            map.insert(path.to_path_buf(), None);
            true
        }
        None => false,
    })
}

fn captured(path: &Path) -> Option<Option<Vec<u8>>> {
    CAPTURE.with(|c| c.borrow().as_ref().and_then(|m| m.get(path).cloned()))
}

/// `fs::read` that sees writes captured by an enclosing [`dry_run`]
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    match captured(path) {
        Some(Some(bytes)) => Ok(bytes),
        Some(None) => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "deleted in dry run",
        )),
        None => fs::read(path),
    }
}

/// `fs::read_to_string` that sees writes captured by an enclosing [`dry_run`]
pub fn read_to_string(path: &Path) -> io::Result<String> {
    let bytes = read(path)?;
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// `Path::exists` that sees writes captured by an enclosing [`dry_run`]
pub fn exists(path: &Path) -> bool {
    match captured(path) {
        Some(entry) => entry.is_some(),
        None => path.exists(),
    }
}

// ---------------------------------------------------------------------------
// Path keys and the last-write ledger
// ---------------------------------------------------------------------------

/// Stable, filesystem-safe directory name for a live file path
pub fn path_key(path: &Path) -> String {
    let key: String = path
        .to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let chars: Vec<char> = key.chars().collect();
    let start = chars.len().saturating_sub(120);
    chars[start..].iter().collect()
}

/// Directory that holds the pre-write snapshots of `path` (LIVE-08)
pub fn backup_dir_for(path: &Path) -> PathBuf {
    crate::config::get_app_config_dir()
        .join("backups")
        .join("live")
        .join(path_key(path))
}

fn state_dir_for(path: &Path) -> PathBuf {
    crate::config::get_app_config_dir()
        .join("live-state")
        .join(path_key(path))
}

/// Files inside CC Switch's own config dir are not live configs
fn is_internal(path: &Path) -> bool {
    path.starts_with(crate::config::get_app_config_dir())
}

/// Remembers the bytes CC Switch just wrote to `path` (LIVE-F2)
pub(crate) fn record_written(path: &Path, bytes: &[u8]) {
    if is_internal(path) || is_capturing() {
        return;
    }
    let dir = state_dir_for(path);
    if let Err(e) = fs::create_dir_all(&dir) {
        log::warn!("创建 live 写入记录目录失败: {e}");
        return;
    }
    if let Err(e) = crate::config::atomic_write_secret(&dir.join("last"), bytes) {
        log::warn!("记录 live 写入内容失败 ({}): {e}", path.display());
    }
}

/// The bytes CC Switch last wrote to `path`, if it has written it since LIVE-F2
pub fn last_written(path: &Path) -> Option<Vec<u8>> {
    fs::read(state_dir_for(path).join("last")).ok()
}

/// How the file on disk relates to the last write made by CC Switch
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalState {
    /// CC Switch never wrote this file (or forgot it): nothing to compare with
    Unknown,
    Unchanged,
    Modified,
    Deleted,
}

pub fn external_state(path: &Path) -> ExternalState {
    let Some(last) = last_written(path) else {
        return ExternalState::Unknown;
    };
    match fs::read(path) {
        Ok(current) if current == last => ExternalState::Unchanged,
        Ok(_) => ExternalState::Modified,
        Err(e) if e.kind() == io::ErrorKind::NotFound => ExternalState::Deleted,
        Err(_) => ExternalState::Modified,
    }
}

/// Accepts the current file content as known ("keep the external edit")
pub fn acknowledge(path: &Path) {
    match fs::read(path) {
        Ok(current) => record_written(path, &current),
        Err(_) => {
            let _ = fs::remove_dir_all(state_dir_for(path));
        }
    }
}

// ---------------------------------------------------------------------------
// Write journal (UX-F7)
// ---------------------------------------------------------------------------

/// One live file written by CC Switch
#[derive(Debug, Clone)]
pub struct JournalEntry {
    pub seq: u64,
    pub path: PathBuf,
    /// Snapshot holding the content before the write (`None` = file did not exist
    /// or was empty, so there is nothing to restore)
    pub backup: Option<PathBuf>,
    pub existed_before: bool,
    pub after_hash: String,
}

const JOURNAL_CAP: usize = 256;

struct Journal {
    next_seq: u64,
    entries: VecDeque<JournalEntry>,
}

static JOURNAL: Mutex<Journal> = Mutex::new(Journal {
    next_seq: 1,
    entries: VecDeque::new(),
});

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Sequence number of the next journal entry; pass it to [`journal_since`]
pub fn journal_seq() -> u64 {
    JOURNAL.lock().unwrap_or_else(|e| e.into_inner()).next_seq
}

pub(crate) fn journal_push(
    path: &Path,
    backup: Option<PathBuf>,
    existed_before: bool,
    after: &[u8],
) {
    if is_internal(path) {
        return;
    }
    let mut journal = JOURNAL.lock().unwrap_or_else(|e| e.into_inner());
    let seq = journal.next_seq;
    journal.next_seq += 1;
    journal.entries.push_back(JournalEntry {
        seq,
        path: path.to_path_buf(),
        backup,
        existed_before,
        after_hash: sha256_hex(after),
    });
    while journal.entries.len() > JOURNAL_CAP {
        journal.entries.pop_front();
    }
}

/// Files written since `seq`, one entry per path: the earliest pre-write snapshot
/// and the latest content hash.
pub fn journal_since(seq: u64) -> Vec<JournalEntry> {
    let journal = JOURNAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut out: Vec<JournalEntry> = Vec::new();
    for entry in journal.entries.iter().filter(|e| e.seq >= seq) {
        if let Some(existing) = out.iter_mut().find(|e| e.path == entry.path) {
            existing.after_hash = entry.after_hash.clone();
        } else {
            out.push(entry.clone());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Format checks (LIVE-F5)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Json,
    Json5,
    Toml,
    Yaml,
}

fn format_for(path: &Path) -> Option<Format> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "json" | "jsonc" => Some(Format::Json),
        "json5" => Some(Format::Json5),
        "toml" => Some(Format::Toml),
        "yaml" | "yml" => Some(Format::Yaml),
        _ => None,
    }
}

fn parses(format: Format, bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let text = text.trim_start_matches('\u{feff}');
    match format {
        Format::Json => crate::config::parse_json_lenient(text).is_ok(),
        Format::Json5 => json5::from_str::<serde_json::Value>(text).is_ok(),
        Format::Toml => toml::from_str::<toml::Table>(text).is_ok(),
        Format::Yaml => serde_yaml::from_str::<serde_yaml::Value>(text).is_ok(),
    }
}

/// Refuses to replace a parseable config with content that no longer parses.
///
/// Empty content is always allowed (an intentional clear), and a file that was
/// missing or already broken may be replaced by anything.
pub(crate) fn precheck_format(
    path: &Path,
    previous: Option<&[u8]>,
    next: &[u8],
) -> Result<(), AppError> {
    let Some(format) = format_for(path) else {
        return Ok(());
    };
    if next.iter().all(u8::is_ascii_whitespace) || parses(format, next) {
        return Ok(());
    }
    // Only guard files that currently parse: a broken or missing file has
    // nothing to protect.
    let Some(prev) = previous else {
        return Ok(());
    };
    if !(prev.iter().all(u8::is_ascii_whitespace) || parses(format, prev)) {
        return Ok(());
    }
    Err(AppError::localized(
        "live.verify_failed",
        format!(
            "拒绝写入 {}：生成的内容无法解析，原文件保持不变",
            path.display()
        ),
        format!(
            "Refusing to write {}: the generated content does not parse; the file was left unchanged",
            path.display()
        ),
    ))
}

/// Re-reads `path` after a write; on a mismatch restores `previous` and errors.
pub(crate) fn verify_written(
    path: &Path,
    intended: &[u8],
    previous: Option<&[u8]>,
) -> Result<(), AppError> {
    let actual = fs::read(path).ok();
    if actual.as_deref() == Some(intended) {
        return Ok(());
    }
    log::error!(
        "live 配置写入校验失败，回滚 {}（读回内容与写入内容不一致）",
        path.display()
    );
    let rollback = match previous {
        Some(bytes) => crate::config::atomic_write_secret(path, bytes),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AppError::io(path, e)),
        },
    };
    if let Err(e) = rollback {
        log::error!("回滚 {} 失败: {e}", path.display());
    }
    Err(AppError::localized(
        "live.verify_failed",
        format!("写入 {} 后读回校验失败，已回滚", path.display()),
        format!(
            "{} did not read back as written; the change was rolled back",
            path.display()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_captures_writes_and_reads_see_them() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.json");
        fs::write(&p, "{}").unwrap();
        let ((), captured) = dry_run(|| {
            crate::config::atomic_write(&p, b"{\"x\":1}").unwrap();
            assert_eq!(read_to_string(&p).unwrap(), "{\"x\":1}");
            crate::config::delete_file(&p).unwrap();
            assert!(!exists(&p));
        });
        assert_eq!(fs::read_to_string(&p).unwrap(), "{}");
        assert_eq!(captured.get(&p), Some(&None));
        assert!(!is_capturing());
    }

    #[test]
    fn precheck_rejects_broken_replacement_of_valid_file() {
        let p = Path::new("/x/config.toml");
        assert!(precheck_format(p, Some(b"a = 1"), b"a = ").is_err());
        assert!(precheck_format(p, Some(b"a = "), b"b = ").is_ok());
        assert!(precheck_format(p, Some(b"a = 1"), b"").is_ok());
        assert!(precheck_format(Path::new("/x/.env"), None, b"%%%").is_ok());
        assert!(precheck_format(Path::new("/x/s.json"), Some(b"{}"), b"{").is_err());
        assert!(precheck_format(Path::new("/x/s.json"), None, b"{").is_ok());
    }

    #[test]
    fn journal_since_merges_per_path() {
        let start = journal_seq();
        let p = PathBuf::from("/nonexistent-live/a.json");
        journal_push(&p, Some(PathBuf::from("/b1")), true, b"one");
        journal_push(&p, Some(PathBuf::from("/b2")), true, b"two");
        let entries: Vec<_> = journal_since(start)
            .into_iter()
            .filter(|e| e.path == p)
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].backup.as_deref(), Some(Path::new("/b1")));
        assert_eq!(entries[0].after_hash, sha256_hex(b"two"));
    }
}
