//! 单元测试共享的环境隔离工具（仅 `cfg(test)`）。
//!
//! - [`EnvVarGuard`]：记录被修改环境变量的原值，并在 Drop 时恢复（即使测试 panic）。
//! - [`TestHome`]：只能在 `#[serial]` 测试中使用（运行时断言），另持有进程级环境锁，创建独立临时目录并把 `CC_SWITCH_TEST_HOME`、
//!   `HOME`、`USERPROFILE` 指向它；Drop 时依次恢复环境变量、删除目录、释放锁。
//!
//! 所有会修改环境变量的测试都应使用这两个类型，而不是手写 set_var/remove_var 恢复逻辑。

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use tempfile::TempDir;

/// 记录并在 Drop 时恢复环境变量。
#[derive(Default)]
pub(crate) struct EnvVarGuard {
    saved: Vec<(String, Option<OsString>)>,
}

impl EnvVarGuard {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn remember(&mut self, key: &str) {
        if !self.saved.iter().any(|(saved, _)| saved == key) {
            self.saved.push((key.to_string(), std::env::var_os(key)));
        }
    }

    pub(crate) fn set(&mut self, key: &str, value: impl AsRef<OsStr>) -> &mut Self {
        self.remember(key);
        std::env::set_var(key, value);
        self
    }

    pub(crate) fn remove(&mut self, key: &str) -> &mut Self {
        self.remember(key);
        std::env::remove_var(key);
        self
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        for (key, value) in self.saved.drain(..).rev() {
            match value {
                Some(value) => std::env::set_var(&key, value),
                None => std::env::remove_var(&key),
            }
        }
    }
}

/// 进程级环境锁；panic 导致的 poison 会被忽略，避免一个失败的测试连带其余测试失败。
fn env_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|err| err.into_inner())
}

/// 隔离的测试 HOME。字段顺序即 Drop 顺序：先恢复环境变量，再删目录，最后释放锁。
pub(crate) struct TestHome {
    env: EnvVarGuard,
    dir: TempDir,
    _lock: MutexGuard<'static, ()>,
}

impl TestHome {
    /// 调用方必须是 `#[serial]` 测试：`#[serial]` 测试之间只靠 serial_test 的锁互斥，
    /// 不持有该锁的 TestHome 会与它们并发修改 HOME。这里在运行时强制这一点。
    pub(crate) fn new() -> Self {
        assert!(
            serial_test::is_locked_serially(None),
            "TestHome::new() must be called from a #[serial] test (on the test's own thread)"
        );
        let lock = env_lock();
        let dir = TempDir::new().expect("create isolated test home");
        let mut env = EnvVarGuard::new();
        env.set("CC_SWITCH_TEST_HOME", dir.path())
            .set("HOME", dir.path())
            .set("USERPROFILE", dir.path());
        #[cfg(windows)]
        env.set("LOCALAPPDATA", dir.path().join("AppData").join("Local"));
        Self {
            env,
            dir,
            _lock: lock,
        }
    }

    pub(crate) fn path(&self) -> &Path {
        self.dir.path()
    }

    #[allow(dead_code)]
    pub(crate) fn path_buf(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }

    /// 在本 guard 生命周期内额外设置/清除的环境变量，同样在 Drop 时恢复。
    pub(crate) fn env(&mut self) -> &mut EnvVarGuard {
        &mut self.env
    }
}

mod tests {
    use super::*;

    // 注：其他测试可能在锁外并发读取环境，因此这里只断言“不再指向已释放的 home”，
    // 而不是与锁外读到的旧值比较。
    #[test]
    #[serial_test::serial]
    fn test_home_restores_env_and_removes_dir_on_drop() {
        let path = {
            let mut home = TestHome::new();
            home.env().set("CC_SWITCH_TEST_SUPPORT_EXTRA", "1");
            assert_eq!(
                std::env::var_os("CC_SWITCH_TEST_HOME").as_deref(),
                Some(home.path().as_os_str())
            );
            assert_eq!(crate::config::get_home_dir(), home.path());
            home.path_buf()
        };
        assert!(!path.exists(), "temp home should be removed");
        assert_ne!(
            std::env::var_os("CC_SWITCH_TEST_HOME").as_deref(),
            Some(path.as_os_str())
        );
        assert!(std::env::var_os("CC_SWITCH_TEST_SUPPORT_EXTRA").is_none());
    }

    #[test]
    #[serial_test::serial]
    fn test_home_restores_env_after_panic() {
        let leaked = std::sync::Mutex::new(None);
        let result = std::panic::catch_unwind(|| {
            let home = TestHome::new();
            *leaked.lock().unwrap() = Some(home.path_buf());
            panic!("boom");
        });
        assert!(result.is_err());
        let path = leaked.into_inner().unwrap().expect("home path recorded");
        assert!(!path.exists(), "temp home removed during unwind");
        assert_ne!(
            std::env::var_os("CC_SWITCH_TEST_HOME").as_deref(),
            Some(path.as_os_str())
        );
        // 锁在 panic 后仍可再次获取
        drop(TestHome::new());
    }

    #[test]
    #[serial_test::serial]
    fn resolve_home_relative_path_uses_test_home() {
        let home = TestHome::new();
        assert_eq!(crate::config::resolve_home_relative_path("~"), home.path());
        assert_eq!(
            crate::config::resolve_home_relative_path("~/a/b"),
            home.path().join("a/b")
        );
        assert_eq!(
            crate::config::resolve_home_relative_path("/abs"),
            PathBuf::from("/abs")
        );
    }
}

/// Loopback HTTP helpers for transport-contract tests of the quota / balance
/// services (connection refused → `Err`, 401 → `Ok(success:false)`, 5xx → `Ok`
/// with the status in the error).
pub(crate) mod loopback {
    use super::EnvVarGuard;
    use std::io::{Read, Write};

    /// Other tests may temporarily set HTTP_PROXY; NO_PROXY keeps loopback
    /// requests direct. The guard restores the old values; callers must be
    /// `#[serial]` tests.
    #[must_use]
    pub(crate) fn ensure_no_proxy_for_loopback() -> EnvVarGuard {
        let mut env = EnvVarGuard::new();
        env.set("NO_PROXY", "127.0.0.1,localhost")
            .set("no_proxy", "127.0.0.1,localhost");
        env
    }

    /// Serve exactly one connection on 127.0.0.1. `response = None` closes the
    /// connection after reading the request (connection dropped before a
    /// response). Returns the server base URL (`http://127.0.0.1:<port>`).
    pub(crate) fn spawn_once_server(
        response: Option<String>,
    ) -> (String, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local listener");
        let port = listener.local_addr().expect("local addr").port();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                if let Some(resp) = response {
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
            }
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    /// Base URL of a port that was just released, so connecting is refused.
    pub(crate) fn refused_base_url() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("local addr").port();
        drop(listener);
        format!("http://127.0.0.1:{port}")
    }

    /// A complete HTTP/1.1 response with a JSON content type.
    pub(crate) fn http_response(status_line: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status_line}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
    }
}
