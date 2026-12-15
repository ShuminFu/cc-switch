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

/// Deadline for a test command that has to reach a line (write a file, exit)
/// before the deadline kills it. On a CI machine busy with parallel builds a
/// shell can take well over 500 ms to start (CCS-261 follow-up).
#[cfg(unix)]
pub(crate) const SHELL_START_DEADLINE: std::time::Duration = std::time::Duration::from_secs(5);

/// Calls `probe` every 20 ms until it returns `Some` or `timeout` passes. Meant
/// for waits on other processes, which a busy machine can delay by seconds;
/// the wait ends as soon as `probe` succeeds.
#[cfg(unix)]
pub(crate) fn poll_until<T>(
    timeout: std::time::Duration,
    mut probe: impl FnMut() -> Option<T>,
) -> Option<T> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Some(found) = probe() {
            return Some(found);
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Waits up to 10 s until `target` (a pid, or `-<pgid>` for a process group)
/// no longer exists; `true` when it is gone. A zombie exists until it is
/// reaped. A target that is not a pid fails the test instead of counting as
/// gone.
#[cfg(unix)]
pub(crate) fn wait_until_gone(target: &str) -> bool {
    let id: libc::pid_t = target
        .parse()
        .unwrap_or_else(|_| panic!("not a pid or -pgid: {target:?}"));
    assert!(
        id.unsigned_abs() > 1,
        "not one process or group: {target:?}"
    );
    poll_until(std::time::Duration::from_secs(10), || {
        // SAFETY: kill(2) with signal 0 sends nothing; it only looks the target up.
        let gone = unsafe { libc::kill(id, 0) } == -1
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        gone.then_some(())
    })
    .is_some()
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
/// requests are both plain GET/HEAD/PUT/DELETE by path here (CCS-205), plus
/// the two listings the orphan sweep reads: `PROPFIND` with `Depth: 1` and
/// S3 `ListObjectsV2` (CCS-225).
pub(crate) mod fake_object_store {
    use crate::services::remote_listing::percent_decode;
    use chrono::{DateTime, Utc};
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
        /// Last-modified time of every file, set when it is written.
        pub modified: HashMap<String, DateTime<Utc>>,
        /// Keys per `ListObjectsV2` page (1000 when unset).
        pub list_page_size: Option<usize>,
        /// Request paths of `PROPFIND` and `ListObjectsV2` requests.
        pub lists: Vec<String>,
    }

    impl State {
        pub fn put_file(&mut self, path: &str, bytes: Vec<u8>) -> u64 {
            self.next_version += 1;
            self.files
                .insert(path.to_string(), (bytes, self.next_version));
            self.modified.insert(path.to_string(), Utc::now());
            self.next_version
        }

        /// Make `path` look `hours` old.
        pub fn backdate(&mut self, path: &str, hours: i64) {
            let at = Utc::now() - chrono::Duration::hours(hours);
            self.modified.insert(path.to_string(), at);
        }

        fn modified_at(&self, path: &str) -> DateTime<Utc> {
            self.modified.get(path).copied().unwrap_or_else(Utc::now)
        }

        /// `PROPFIND` (`Depth: 1`) of `collection`: itself plus the files
        /// directly inside it.
        fn propfind(&self, collection: &str) -> String {
            let collection = format!("{}/", collection.trim_end_matches('/'));
            let mut xml = format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus xmlns:D=\"DAV:\">\
                 <D:response><D:href>{collection}</D:href><D:propstat><D:prop>\
                 <D:resourcetype><D:collection/></D:resourcetype></D:prop>\
                 <D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
            );
            let mut paths: Vec<&String> = self
                .files
                .keys()
                .filter(|path| {
                    path.strip_prefix(&collection)
                        .is_some_and(|file| !file.is_empty() && !file.contains('/'))
                })
                .collect();
            paths.sort();
            for path in paths {
                let modified = self.modified_at(path).format("%a, %d %b %Y %H:%M:%S GMT");
                xml.push_str(&format!(
                    "<D:response><D:href>{path}</D:href><D:propstat><D:prop><D:resourcetype/>\
                     <D:getlastmodified>{modified}</D:getlastmodified></D:prop>\
                     <D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
                ));
            }
            xml.push_str("</D:multistatus>");
            xml
        }

        /// One `ListObjectsV2` page for the bucket at `bucket_path` (path
        /// style, `/bucket/`); continuation tokens are key offsets.
        fn list_objects(&self, bucket_path: &str, query: &str) -> String {
            let param = |name: &str| {
                query.split('&').find_map(|pair| {
                    let (key, value) = pair.split_once('=')?;
                    (key == name).then(|| percent_decode(value))
                })
            };
            let prefix = param("prefix").unwrap_or_default();
            let delimiter = param("delimiter");
            let start: usize = param("continuation-token")
                .and_then(|token| token.parse().ok())
                .unwrap_or(0);
            let page_size = self.list_page_size.unwrap_or(1000);
            let mut keys: Vec<(String, &String)> = self
                .files
                .keys()
                .filter_map(|path| Some((percent_decode(path.strip_prefix(bucket_path)?), path)))
                .filter(|(key, _)| {
                    key.strip_prefix(prefix.as_str()).is_some_and(|rest| {
                        delimiter
                            .as_deref()
                            .is_none_or(|delimiter| !rest.contains(delimiter))
                    })
                })
                .collect();
            keys.sort();
            let page: Vec<_> = keys.iter().skip(start).take(page_size).collect();
            let truncated = start + page.len() < keys.len();
            let escape = |text: &str| {
                text.replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
            };
            let mut xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ListBucketResult \
                 xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><Prefix>{}</Prefix>\
                 <KeyCount>{}</KeyCount><IsTruncated>{truncated}</IsTruncated>",
                escape(&prefix),
                page.len()
            );
            for (key, path) in page {
                let modified = self.modified_at(path).format("%Y-%m-%dT%H:%M:%S%.3fZ");
                xml.push_str(&format!(
                    "<Contents><Key>{}</Key><LastModified>{modified}</LastModified>\
                     <Size>{}</Size></Contents>",
                    escape(key),
                    self.files[*path].0.len()
                ));
            }
            if truncated {
                xml.push_str(&format!(
                    "<NextContinuationToken>{}</NextContinuationToken>",
                    start + page_size
                ));
            }
            xml.push_str("</ListBucketResult>");
            xml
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
                        let list_query = path
                            .split_once('?')
                            .filter(|(_, query)| query.split('&').any(|p| p == "list-type=2"));
                        match method.as_str() {
                            "MKCOL" => ("201 Created", None, Vec::new()),
                            "PROPFIND" if headers.get("depth").map(String::as_str) == Some("1") => {
                                st.lists.push(path.clone());
                                let xml = st.propfind(&path);
                                ("207 Multi-Status", None, xml.into_bytes())
                            }
                            "GET" if list_query.is_some() => {
                                let (bucket_path, query) = list_query.unwrap();
                                st.lists.push(path.clone());
                                let xml = st.list_objects(bucket_path, query);
                                ("200 OK", None, xml.into_bytes())
                            }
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
                                st.modified.remove(&path);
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
