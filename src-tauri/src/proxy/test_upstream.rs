//! Test harness for proxy integration tests (QA-04): a mock upstream
//! provider on an ephemeral port, an isolated home directory and helpers to
//! seed providers and run the proxy on port 0.

use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::IntoResponse;
use serde_json::{json, Value};

use crate::database::Database;
use crate::provider::Provider;

/// What the mock upstream answers.
#[derive(Clone, Debug)]
pub(crate) enum Reply {
    /// 200 with an Anthropic Messages response whose text is the label.
    Ok,
    /// Fixed status and raw body.
    Raw(u16, String),
}

#[derive(Clone, Debug)]
pub(crate) struct Hit {
    pub path: String,
    pub headers: HeaderMap,
    pub body: Value,
}

pub(crate) struct MockUpstream {
    pub base_url: String,
    pub label: String,
    pub hits: Arc<Mutex<Vec<Hit>>>,
    pub reply: Arc<Mutex<Reply>>,
    task: tokio::task::JoinHandle<()>,
}

impl MockUpstream {
    pub(crate) async fn spawn(label: &str) -> Self {
        let hits: Arc<Mutex<Vec<Hit>>> = Arc::new(Mutex::new(Vec::new()));
        let reply = Arc::new(Mutex::new(Reply::Ok));
        let (h, r, l) = (hits.clone(), reply.clone(), label.to_string());
        let app = axum::Router::new().fallback(move |uri: Uri, headers: HeaderMap, body: Bytes| {
            let (hits, reply, label) = (h.clone(), r.clone(), l.clone());
            async move {
                hits.lock().unwrap().push(Hit {
                    path: uri.path().to_string(),
                    headers,
                    body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                });
                let reply = reply.lock().unwrap().clone();
                match reply {
                    Reply::Ok => (
                        StatusCode::OK,
                        [("content-type", "application/json")],
                        json!({
                            "id": format!("msg_{label}"),
                            "type": "message",
                            "role": "assistant",
                            "model": "claude-test",
                            "content": [{"type": "text", "text": format!("hello from {label}")}],
                            "stop_reason": "end_turn",
                            "stop_sequence": null,
                            "usage": {"input_tokens": 3, "output_tokens": 5}
                        })
                        .to_string(),
                    )
                        .into_response(),
                    Reply::Raw(status, body) => (
                        StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
                        [("content-type", "application/json")],
                        body,
                    )
                        .into_response(),
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self {
            base_url: format!("http://{addr}"),
            label: label.to_string(),
            hits,
            reply,
            task,
        }
    }

    pub(crate) fn set_reply(&self, reply: Reply) {
        *self.reply.lock().unwrap() = reply;
    }

    pub(crate) fn hit_count(&self) -> usize {
        self.hits.lock().unwrap().len()
    }

    /// Claude provider pointing at this upstream with its own key.
    pub(crate) fn claude_provider(&self, id: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            format!("Upstream {}", self.label),
            json!({"env": {
                "ANTHROPIC_BASE_URL": self.base_url,
                "ANTHROPIC_AUTH_TOKEN": self.key(),
            }}),
            None,
        )
    }

    pub(crate) fn key(&self) -> String {
        format!("sk-upstream-key-{}-0123456789", self.label)
    }
}

impl Drop for MockUpstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Points HOME / USERPROFILE / CC_SWITCH_TEST_HOME at a temp dir for the
/// lifetime of the guard. Tests using it must be `#[serial]`.
pub(crate) struct TestHome {
    _dir: tempfile::TempDir,
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl TestHome {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = Vec::new();
        for key in ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"] {
            saved.push((key, std::env::var_os(key)));
            std::env::set_var(key, dir.path());
        }
        // The settings cache is process-wide: without a reload, a current
        // provider left by an earlier test (e.g. "b") makes a switch to "b"
        // look like a no-op, which made the takeover tests flaky.
        crate::settings::reload_settings().expect("reload settings");
        Self { _dir: dir, saved }
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        for (key, value) in self.saved.drain(..) {
            match value {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
    }
}

/// In-memory DB with the proxy on an ephemeral port and the given Claude
/// providers saved (the first one current).
pub(crate) async fn db_with_claude_providers(providers: &[Provider]) -> Arc<Database> {
    // The app installs the ring provider at startup (lib.rs run()); the
    // upstream TLS client needs it even when talking plain HTTP.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let db = Arc::new(Database::memory().expect("memory db"));
    let mut config = db.get_proxy_config().await.expect("proxy config");
    config.listen_port = 0;
    db.update_proxy_config(config).await.expect("update config");
    for p in providers {
        db.save_provider("claude", p).expect("save provider");
    }
    if let Some(first) = providers.first() {
        db.set_current_provider("claude", &first.id)
            .expect("set current");
    }
    db
}

/// A client that never goes through a system proxy.
pub(crate) fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

/// POST a minimal Claude Messages request through the proxy.
pub(crate) async fn post_messages(
    client: &reqwest::Client,
    proxy_port: u16,
    token: &str,
) -> reqwest::Result<reqwest::Response> {
    client
        .post(format!("http://127.0.0.1:{proxy_port}/v1/messages"))
        .header("content-type", "application/json")
        .header("x-api-key", token)
        .header("anthropic-version", "2023-06-01")
        .body(
            json!({
                "model": "claude-test",
                "max_tokens": 16,
                "messages": [{"role": "user", "content": "hi"}]
            })
            .to_string(),
        )
        .send()
        .await
}

/// Text of the first content block of a Messages response.
pub(crate) async fn response_text(resp: reqwest::Response) -> String {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    let v: Value = serde_json::from_str(&body)
        .unwrap_or_else(|_| panic!("non-JSON response ({status}): {body}"));
    v["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("unexpected response ({status}): {body}"))
        .to_string()
}
