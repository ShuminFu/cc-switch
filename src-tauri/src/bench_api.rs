//! Entry points for the criterion benchmarks in `benches/` (CCS-1107).
//! Compiled with the `bench` feature only; nothing here is used by the app.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::database::Database;
use crate::provider::Provider;
use crate::proxy::server::ProxyServer;
use crate::proxy::types::ProxyConfig;

/// A Messages request whose user text is `text_bytes` long.
pub fn messages_body(text_bytes: usize) -> bytes::Bytes {
    let body = json!({
        "model": "claude-bench",
        "max_tokens": 16,
        "messages": [{"role": "user", "content": "x".repeat(text_bytes)}]
    });
    bytes::Bytes::from(serde_json::to_vec(&body).expect("body serializes"))
}

/// The proxy's own work on a request body, without the network: parse,
/// routing features and token estimate (one walk), provider model mapping
/// and serialization of the outbound body. Returns the outbound size.
pub fn body_work(raw: &[u8], provider: &Provider) -> usize {
    let body: Value = serde_json::from_slice(raw).expect("valid JSON");
    let model = body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let features = crate::proxy::routing::rules::features_of(model, &body);
    std::hint::black_box(features.context_tokens);
    let (mapped, _, _) = crate::proxy::model_mapper::apply_model_mapping(body, provider);
    serde_json::to_vec(&mapped).expect("body serializes").len()
}

/// A Claude provider pointing at `base_url`.
pub fn provider(base_url: &str) -> Provider {
    Provider::with_id(
        "bench".to_string(),
        "Bench".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": base_url,
                "ANTHROPIC_AUTH_TOKEN": "bench-key",
                "ANTHROPIC_DEFAULT_SONNET_MODEL": "bench-sonnet"
            }
        }),
        None,
    )
}

/// A running proxy in front of a local upstream that answers every request
/// with a small Messages response: the full request path (ingress,
/// handler, routing, forwarder, usage recording) per call to [`Self::post`].
pub struct ProxyRoundTrip {
    runtime: tokio::runtime::Runtime,
    server: ProxyServer,
    client: reqwest::Client,
    url: String,
    _home: tempfile::TempDir,
}

impl ProxyRoundTrip {
    pub fn start() -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime");
        let home = tempfile::tempdir().expect("temp home");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
        let _ = rustls::crypto::ring::default_provider().install_default();
        let (server, url) = runtime.block_on(async {
            crate::settings::reload_settings().expect("reload settings");
            let upstream = spawn_upstream().await;
            let db = Arc::new(Database::memory().expect("database"));
            let provider = provider(&upstream);
            db.save_provider("claude", &provider)
                .expect("save provider");
            db.set_current_provider("claude", &provider.id)
                .expect("current provider");
            crate::settings::set_current_provider(
                &crate::app_config::AppType::Claude,
                Some(&provider.id),
            )
            .expect("current provider setting");
            let config = ProxyConfig {
                listen_address: "127.0.0.1".to_string(),
                listen_port: 0,
                ..ProxyConfig::default()
            };
            let server = ProxyServer::new(config, db, None);
            let info = server.start().await.expect("start proxy");
            (
                server,
                format!("http://127.0.0.1:{}/v1/messages", info.port),
            )
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client");
        Self {
            runtime,
            server,
            client,
            url,
            _home: home,
        }
    }

    /// Sends `body` through the proxy; returns the response status.
    pub fn post(&self, body: &bytes::Bytes) -> u16 {
        self.runtime.block_on(async {
            let response = self
                .client
                .post(&self.url)
                .header("x-api-key", "client-key")
                .header("anthropic-version", "2023-06-01")
                .header("content-type", "application/json")
                .body(body.clone())
                .send()
                .await
                .expect("request to proxy");
            let status = response.status().as_u16();
            let _ = response.bytes().await;
            status
        })
    }
}

impl Drop for ProxyRoundTrip {
    fn drop(&mut self) {
        let _ = self.runtime.block_on(self.server.stop());
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}

async fn spawn_upstream() -> String {
    let response = json!({
        "id": "msg_bench",
        "type": "message",
        "role": "assistant",
        "model": "bench-sonnet",
        "content": [{"type": "text", "text": "ok"}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 2, "output_tokens": 1}
    })
    .to_string();
    let app = axum::Router::new().fallback(move |_body: axum::body::Bytes| {
        let response = response.clone();
        async move {
            axum::response::Response::builder()
                .status(200)
                .header("content-type", "application/json")
                .body(axum::body::Body::from(response))
                .expect("response")
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind upstream");
    let addr = listener.local_addr().expect("upstream address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[cfg(test)]
mod tests {
    /// The benchmark's request path works end to end (so a broken bench
    /// shows up in `cargo test`, not only in `cargo bench`).
    #[test]
    #[serial_test::serial]
    fn round_trip_and_body_work_run() {
        let body = super::messages_body(1024 * 1024);
        let provider = super::provider("http://127.0.0.1:9");
        assert!(super::body_work(&body, &provider) > 1024 * 1024);
        let proxy = super::ProxyRoundTrip::start();
        assert_eq!(proxy.post(&body), 200);
    }
}
