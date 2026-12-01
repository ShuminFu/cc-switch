//! One proxy per database (MO-01).
//!
//! Whoever runs the proxy (the desktop app or `cc-switch-cli proxy serve`)
//! holds an OS file lock on `proxy.lock` in the database folder. The lock is
//! released when the proxy stops or the process dies, so a crash never
//! leaves a stale lock behind. Details of the holder (pid, address, kind)
//! are written to `proxy-instance.json` next to it: on Windows a locked file
//! cannot be read by other processes.
//!
//! Several servers inside one process (restart on a port change, tests)
//! share the lock through a per-path reference count.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

const LOCK_FILE: &str = "proxy.lock";
const INFO_FILE: &str = "proxy-instance.json";

/// Who holds the lock.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyInstanceInfo {
    pub pid: u32,
    /// `app` (desktop window) or `headless` (`cc-switch-cli proxy serve`).
    pub kind: String,
    pub address: String,
    pub port: u16,
    pub started_at: String,
}

struct Held {
    _file: File,
    count: usize,
}

fn held() -> &'static Mutex<HashMap<PathBuf, Held>> {
    static HELD: OnceLock<Mutex<HashMap<PathBuf, Held>>> = OnceLock::new();
    HELD.get_or_init(|| Mutex::new(HashMap::new()))
}

static HEADLESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Mark this process as the headless service (recorded in the info file).
pub fn set_headless(headless: bool) {
    HEADLESS.store(headless, std::sync::atomic::Ordering::Relaxed);
}

fn kind() -> &'static str {
    if HEADLESS.load(std::sync::atomic::Ordering::Relaxed) {
        "headless"
    } else {
        "app"
    }
}

/// Tests that do not use an isolated home never lock the real data dir.
fn enabled() -> bool {
    !cfg!(test) || std::env::var_os("CC_SWITCH_TEST_HOME").is_some()
}

/// The database folder the lock protects.
pub fn data_dir() -> PathBuf {
    crate::config::get_app_config_dir()
}

/// Held while this process runs a proxy on the database in `dir`.
#[derive(Debug)]
pub struct InstanceGuard {
    dir: Option<PathBuf>,
}

impl InstanceGuard {
    /// Record the address the proxy actually listens on.
    pub fn publish(&self, address: &str, port: u16) {
        let Some(dir) = &self.dir else { return };
        let info = ProxyInstanceInfo {
            pid: std::process::id(),
            kind: kind().to_string(),
            address: address.to_string(),
            port,
            started_at: chrono::Utc::now().to_rfc3339(),
        };
        if let Ok(bytes) = serde_json::to_vec_pretty(&info) {
            if let Err(e) = crate::config::atomic_write(&dir.join(INFO_FILE), &bytes) {
                log::debug!("[instance-lock] could not write {INFO_FILE}: {e}");
            }
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        let Some(dir) = self.dir.take() else { return };
        let mut map = held().lock().unwrap_or_else(|e| e.into_inner());
        let last = match map.get_mut(&dir) {
            Some(h) if h.count > 1 => {
                h.count -= 1;
                false
            }
            Some(_) => true,
            None => false,
        };
        if last {
            let _ = std::fs::remove_file(dir.join(INFO_FILE));
            // Dropping the file releases the OS lock.
            map.remove(&dir);
        }
    }
}

/// Outcome of one lock attempt.
enum TryLock {
    Locked(File),
    Busy,
    Failed(std::io::Error),
}

fn lock_options() -> OpenOptions {
    let mut opts = OpenOptions::new();
    opts.create(true).truncate(false).read(true).write(true);
    // Windows: an exclusive (share mode 0) handle is the lock; another open
    // fails with a sharing violation until the handle is closed.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut opts, 0);
    opts
}

/// Open `proxy.lock` and take an exclusive, non-blocking lock on it
/// (`flock` on Unix, an exclusive handle on Windows). The lock lives as
/// long as the returned file.
fn try_lock_in(dir: &Path) -> TryLock {
    if let Err(e) = std::fs::create_dir_all(dir) {
        return TryLock::Failed(e);
    }
    let file = match lock_options().open(dir.join(LOCK_FILE)) {
        Ok(f) => f,
        // ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION
        #[cfg(windows)]
        Err(e) if matches!(e.raw_os_error(), Some(32) | Some(33)) => return TryLock::Busy,
        Err(e) => return TryLock::Failed(e),
    };
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        // SAFETY: flock on a file descriptor owned for the call's duration.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            return if err.kind() == std::io::ErrorKind::WouldBlock {
                TryLock::Busy
            } else {
                TryLock::Failed(err)
            };
        }
    }
    TryLock::Locked(file)
}

fn read_info(dir: &Path) -> ProxyInstanceInfo {
    std::fs::read_to_string(dir.join(INFO_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Take the lock for `dir`; `Err` names the other process that holds it.
pub fn acquire_in(dir: &Path) -> Result<InstanceGuard, ProxyInstanceInfo> {
    let dir = dir.to_path_buf();
    let mut map = held().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(h) = map.get_mut(&dir) {
        h.count += 1;
        return Ok(InstanceGuard { dir: Some(dir) });
    }
    match try_lock_in(&dir) {
        TryLock::Locked(file) => {
            map.insert(
                dir.clone(),
                Held {
                    _file: file,
                    count: 1,
                },
            );
            Ok(InstanceGuard { dir: Some(dir) })
        }
        TryLock::Busy => Err(read_info(&dir)),
        TryLock::Failed(e) => {
            // A read-only data dir must not stop the proxy.
            log::warn!("[instance-lock] locking {LOCK_FILE} failed: {e}; continuing unlocked");
            Ok(InstanceGuard { dir: None })
        }
    }
}

pub fn acquire() -> Result<InstanceGuard, ProxyInstanceInfo> {
    if !enabled() {
        return Ok(InstanceGuard { dir: None });
    }
    acquire_in(&data_dir())
}

/// The proxy another process runs on the database in `dir`, if any.
pub fn running_elsewhere_in(dir: &Path) -> Option<ProxyInstanceInfo> {
    if held()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(dir)
    {
        return None;
    }
    match try_lock_in(dir) {
        TryLock::Locked(_) => None, // free; released right away
        TryLock::Busy => Some(read_info(dir)),
        TryLock::Failed(_) => None,
    }
}

pub fn running_elsewhere() -> Option<ProxyInstanceInfo> {
    if !enabled() {
        return None;
    }
    running_elsewhere_in(&data_dir())
}

/// English text for logs and the CLI.
pub fn describe(info: &ProxyInstanceInfo) -> String {
    let who = if info.kind.is_empty() {
        "another process".to_string()
    } else {
        format!("the {} (pid {})", info.kind, info.pid)
    };
    if info.port > 0 {
        format!(
            "the CC Switch proxy is already running elsewhere: {who} on {}:{}",
            info.address, info.port
        )
    } else {
        format!("the CC Switch proxy is already running elsewhere: {who}")
    }
}

/// The error commands return when another process runs the proxy.
pub fn running_elsewhere_error(info: &ProxyInstanceInfo) -> crate::error::AppError {
    let place = if info.port > 0 {
        format!("{}:{}", info.address, info.port)
    } else {
        String::new()
    };
    crate::error::AppError::localized(
        "proxy.running_elsewhere",
        format!(
            "代理已在其他地方运行（{} pid {} {place}）",
            info.kind, info.pid
        ),
        format!(
            "Proxy running elsewhere ({} pid {} {place})",
            info.kind, info.pid
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_process_lock_is_reported_and_same_process_shares() {
        let dir = tempfile::tempdir().unwrap();
        let a = acquire_in(dir.path()).expect("first");
        a.publish("127.0.0.1", 15721);
        // Same process: shared, never "elsewhere".
        let b = acquire_in(dir.path()).expect("shared");
        assert_eq!(running_elsewhere_in(dir.path()), None);

        // Another open file (as another process would do) is refused.
        assert!(matches!(try_lock_in(dir.path()), TryLock::Busy));
        let info = read_info(dir.path());
        assert_eq!(info.port, 15721);
        assert_eq!(info.pid, std::process::id());
        assert!(describe(&info).contains("running elsewhere"));

        drop(a);
        assert!(matches!(try_lock_in(dir.path()), TryLock::Busy));
        drop(b);
        assert!(
            matches!(try_lock_in(dir.path()), TryLock::Locked(_)),
            "released after the last guard"
        );
        assert!(!dir.path().join(INFO_FILE).exists());
    }
}
