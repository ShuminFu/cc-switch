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

/// Minimal in-memory HTTP object store: WebDAV (CCS-137) and S3 path-style
/// requests are both plain GET/HEAD/PUT/DELETE by path here (CCS-205).
pub(crate) mod fake_object_store {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Conditional {
        /// Honors If-Match / If-None-Match.
        Supported,
        /// Ignores the headers entirely.
        Ignored,
        /// Answers 501 to any PUT that carries a precondition.
        Rejected,
    }

    #[derive(Default)]
    pub(crate) struct State {
        pub files: HashMap<String, (Vec<u8>, u64)>,
        pub puts: Vec<String>,
        pub deletes: Vec<String>,
        pub next_version: u64,
        /// After the first manifest GET, replace the manifest with these bytes
        /// (another device uploading between fetch and PUT).
        pub replace_manifest_after_get: Option<Vec<u8>>,
    }

    impl State {
        pub fn put_file(&mut self, path: &str, bytes: Vec<u8>) -> u64 {
            self.next_version += 1;
            self.files
                .insert(path.to_string(), (bytes, self.next_version));
            self.next_version
        }
    }

    fn etag(version: u64) -> String {
        format!("\"v{version}\"")
    }

    pub(crate) async fn spawn(
        mode: Conditional,
        state: Arc<Mutex<State>>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let state = state.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 8192];
                    let (method, path, headers, body_start) = loop {
                        let n = socket.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        let mut hdrs = [httparse::EMPTY_HEADER; 64];
                        let mut req = httparse::Request::new(&mut hdrs);
                        if let Ok(httparse::Status::Complete(len)) = req.parse(&buf) {
                            let headers: HashMap<String, String> = req
                                .headers
                                .iter()
                                .map(|h| {
                                    (
                                        h.name.to_ascii_lowercase(),
                                        String::from_utf8_lossy(h.value).to_string(),
                                    )
                                })
                                .collect();
                            break (
                                req.method.unwrap().to_string(),
                                req.path.unwrap().to_string(),
                                headers,
                                len,
                            );
                        }
                    };
                    let content_length: usize = headers
                        .get("content-length")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    while buf.len() < body_start + content_length {
                        let n = socket.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    let body = buf[body_start..].to_vec();

                    let mut head_len = None;
                    let (status, etag_header, resp_body) = {
                        let mut st = state.lock().unwrap();
                        match method.as_str() {
                            "MKCOL" => ("201 Created", None, Vec::new()),
                            "GET" | "HEAD" => match st.files.get(&path).cloned() {
                                Some((bytes, version)) => {
                                    if method == "GET" && path.ends_with("manifest.json") {
                                        if let Some(next) = st.replace_manifest_after_get.take() {
                                            st.put_file(&path, next);
                                        }
                                    }
                                    let body = if method == "GET" {
                                        bytes
                                    } else {
                                        head_len = Some(bytes.len());
                                        Vec::new()
                                    };
                                    ("200 OK", Some(etag(version)), body)
                                }
                                None => ("404 Not Found", None, Vec::new()),
                            },
                            "PUT" => {
                                let if_match = headers.get("if-match").cloned();
                                let if_none = headers.get("if-none-match").cloned();
                                let current = st.files.get(&path).map(|(_, v)| etag(*v));
                                let has_precondition = if_match.is_some() || if_none.is_some();
                                if mode == Conditional::Rejected && has_precondition {
                                    ("501 Not Implemented", None, Vec::new())
                                } else if mode == Conditional::Supported
                                    && ((if_match.is_some() && if_match != current)
                                        || (if_none.as_deref() == Some("*") && current.is_some()))
                                {
                                    ("412 Precondition Failed", None, Vec::new())
                                } else {
                                    st.puts.push(path.clone());
                                    let version = st.put_file(&path, body);
                                    ("201 Created", Some(etag(version)), Vec::new())
                                }
                            }
                            "DELETE" => {
                                st.deletes.push(path.clone());
                                match st.files.remove(&path) {
                                    Some(_) => ("204 No Content", None, Vec::new()),
                                    None => ("404 Not Found", None, Vec::new()),
                                }
                            }
                            _ => ("405 Method Not Allowed", None, Vec::new()),
                        }
                    };
                    let mut resp = format!(
                        "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n",
                        head_len.unwrap_or(resp_body.len())
                    );
                    if let Some(etag) = etag_header {
                        resp.push_str(&format!("etag: {etag}\r\n"));
                    }
                    resp.push_str("\r\n");
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.write_all(&resp_body).await;
                    let _ = socket.flush().await;
                });
            }
        });
        (base, handle)
    }
}
