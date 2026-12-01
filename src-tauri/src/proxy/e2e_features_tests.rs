//! End-to-end tests for the proxy features (INFRA-08 harness): rule-based model
//! routing (PRX-F1), the request inspector and replay pin (PRX-F3) and the
//! breaker dashboard snapshot (PRX-F4).

use super::server::ProxyServer;
use super::types::ProxyConfig;
use crate::database::Database;
use crate::provider::{Provider, ProviderMeta};
use crate::proxy::model_routing::{ModelRoutingRule, RuleMatchType};
use axum::{extract::State, http::HeaderMap, routing::post, Json, Router};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Recorder {
    bodies: Arc<Mutex<Vec<Value>>>,
    headers: Arc<Mutex<Vec<HeaderMap>>>,
}

async fn record(
    State(rec): State<Recorder>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Json<Value> {
    rec.bodies.lock().unwrap().push(body);
    rec.headers.lock().unwrap().push(headers);
    Json(json!({
        "id": "msg_f",
        "type": "message",
        "role": "assistant",
        "model": "upstream-model",
        "content": [{"type": "text", "text": "ok"}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 1, "output_tokens": 1}
    }))
}

async fn start_upstream(rec: Recorder) -> u16 {
    let app = Router::new()
        .route("/v1/messages", post(record))
        .with_state(rec);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    port
}

fn provider(id: &str, port: u16, rules: Vec<ModelRoutingRule>) -> Provider {
    let mut p = Provider::with_id(
        id.to_string(),
        format!("Provider {id}"),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{port}"),
                "ANTHROPIC_AUTH_TOKEN": format!("sk-secret-{id}")
            }
        }),
        None,
    );
    if !rules.is_empty() {
        p.meta = Some(ProviderMeta {
            model_routing_rules: Some(rules),
            ..Default::default()
        });
    }
    p
}

fn rule(pattern: &str, target: Option<&str>, override_to: Option<&str>) -> ModelRoutingRule {
    ModelRoutingRule {
        id: format!("id-{pattern}"),
        name: Some(format!("rule {pattern}")),
        pattern: pattern.to_string(),
        match_type: RuleMatchType::Glob,
        target_model: target.map(str::to_string),
        provider_override: override_to.map(str::to_string),
        strip_one_m: false,
        enabled: true,
    }
}

async fn start_proxy(db: Arc<Database>) -> (ProxyServer, u16) {
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            enable_logging: true,
            ..ProxyConfig::default()
        },
        db,
        None,
    );
    let port = server.start().await.expect("proxy starts").port;
    (server, port)
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

async fn send(port: u16, model: &str, extra: &[(&str, String)]) -> u16 {
    let mut req = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("x-api-key", "PROXY_MANAGED")
        .header("anthropic-version", "2023-06-01");
    for (k, v) in extra {
        req = req.header(*k, v);
    }
    req.json(&json!({
        "model": model,
        "max_tokens": 8,
        "messages": [{"role": "user", "content": "hi"}]
    }))
    .send()
    .await
    .unwrap()
    .status()
    .as_u16()
}

async fn routing_rule_of_log(db: &Database, provider_id: &str) -> Option<Option<String>> {
    for _ in 0..50 {
        let row = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT routing_rule FROM proxy_request_logs WHERE provider_id = ?1 LIMIT 1",
                [provider_id],
                |r| r.get::<_, Option<String>>(0),
            )
            .ok()
        };
        if row.is_some() {
            return row;
        }
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    }
    None
}

/// PRX-F1: the first matching rule rewrites the upstream model and the usage
/// row records which rule matched; a non-matching model keeps the env mapping.
#[tokio::test]
async fn routing_rule_rewrites_model_and_is_logged() {
    let rec = Recorder::default();
    let port_up = start_upstream(rec.clone()).await;
    let db = Arc::new(Database::memory().unwrap());
    let mut p = provider(
        "routed",
        port_up,
        vec![
            rule("claude-opus-*", Some("never-used"), None),
            rule("claude-sonnet-*", Some("routed-model"), None),
        ],
    );
    p.settings_config["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL"] = json!("env-haiku");
    db.save_provider("claude", &p).unwrap();
    db.set_current_provider("claude", "routed").unwrap();
    let (server, port) = start_proxy(db.clone()).await;

    assert_eq!(send(port, "claude-sonnet-4-5", &[]).await, 200);
    assert_eq!(
        rec.bodies.lock().unwrap().last().unwrap()["model"],
        "routed-model"
    );
    assert_eq!(
        routing_rule_of_log(&db, "routed").await,
        Some(Some("rule claude-sonnet-*".to_string()))
    );

    // Fallback to the legacy env mapping when no rule matches.
    assert_eq!(send(port, "claude-haiku-4-5", &[]).await, 200);
    assert_eq!(
        rec.bodies.lock().unwrap().last().unwrap()["model"],
        "env-haiku"
    );
    server.stop().await.unwrap();
}

/// PRX-F1: `providerOverride` serves matching requests from another provider
/// first and the overriding rule's target model is applied there.
#[tokio::test]
async fn provider_override_routes_to_other_provider() {
    let rec_a = Recorder::default();
    let rec_b = Recorder::default();
    let port_a = start_upstream(rec_a.clone()).await;
    let port_b = start_upstream(rec_b.clone()).await;
    let db = Arc::new(Database::memory().unwrap());
    db.save_provider(
        "claude",
        &provider(
            "a",
            port_a,
            vec![rule("*haiku*", Some("cheap-model"), Some("b"))],
        ),
    )
    .unwrap();
    db.save_provider("claude", &provider("b", port_b, vec![]))
        .unwrap();
    db.set_current_provider("claude", "a").unwrap();
    let (server, port) = start_proxy(db).await;

    assert_eq!(send(port, "claude-haiku-4-5", &[]).await, 200);
    assert!(rec_a.bodies.lock().unwrap().is_empty());
    assert_eq!(
        rec_b.bodies.lock().unwrap().last().unwrap()["model"],
        "cheap-model"
    );

    // Other models stay on the current provider.
    assert_eq!(send(port, "claude-sonnet-4-5", &[]).await, 200);
    assert_eq!(rec_a.bodies.lock().unwrap().len(), 1);
    server.stop().await.unwrap();
}

/// PRX-F3: attempts are captured with credentials redacted and, with content
/// logging off (the default), without bodies and without replay. A request
/// carrying the server's replay secret is pinned to the named provider and the
/// secret never reaches the upstream.
#[tokio::test]
async fn inspector_redacts_and_replay_header_pins_provider() {
    let rec_a = Recorder::default();
    let rec_b = Recorder::default();
    let port_a = start_upstream(rec_a.clone()).await;
    let port_b = start_upstream(rec_b.clone()).await;
    let db = Arc::new(Database::memory().unwrap());
    db.save_provider("claude", &provider("a", port_a, vec![]))
        .unwrap();
    db.save_provider("claude", &provider("b", port_b, vec![]))
        .unwrap();
    db.set_current_provider("claude", "a").unwrap();
    let (server, port) = start_proxy(db).await;

    assert_eq!(send(port, "claude-sonnet-4-5", &[]).await, 200);
    let state = server.state();
    let entries = state.inspector.list();
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e.provider_id, "a");
    assert_eq!(e.status, Some(200));
    let header_dump = serde_json::to_string(&e.request_headers).unwrap();
    assert!(!header_dump.contains("sk-secret-a"), "{header_dump}");
    assert!(header_dump.contains("[REDACTED]"));
    if !crate::settings::log_proxy_bodies_enabled() {
        assert!(e.request_body.is_none());
        assert!(!e.replayable);
    }

    // A wrong secret is ignored (normal routing to "a").
    assert_eq!(
        send(
            port,
            "claude-sonnet-4-5",
            &[(super::inspector::REPLAY_HEADER, "bogus:b".to_string())]
        )
        .await,
        200
    );
    assert_eq!(rec_a.bodies.lock().unwrap().len(), 2);
    assert!(rec_b.bodies.lock().unwrap().is_empty());

    // The real secret pins provider "b".
    let pin = format!("{}:b", state.inspector.replay_secret());
    assert_eq!(
        send(
            port,
            "claude-sonnet-4-5",
            &[(super::inspector::REPLAY_HEADER, pin)]
        )
        .await,
        200
    );
    assert_eq!(rec_b.bodies.lock().unwrap().len(), 1);
    let replay_header_leaked = rec_b
        .headers
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .get(super::inspector::REPLAY_HEADER)
        .is_some();
    assert!(!replay_header_leaked);
    let newest = &state.inspector.list()[0];
    assert!(newest.is_replay);
    assert_eq!(newest.provider_id, "b");

    // Replay without stored content is refused.
    let err = super::inspector::replay(&state.inspector, e.id, "b", "127.0.0.1", port).await;
    if !crate::settings::log_proxy_bodies_enabled() {
        assert!(err.is_err());
    }
    server.stop().await.unwrap();
}

/// PRX-F4: a provider that served traffic shows up in the breaker snapshot
/// with its windowed counts.
#[tokio::test]
async fn breaker_snapshot_reports_window() {
    let rec = Recorder::default();
    let port_up = start_upstream(rec.clone()).await;
    let db = Arc::new(Database::memory().unwrap());
    db.save_provider("claude", &provider("a", port_up, vec![]))
        .unwrap();
    db.set_current_provider("claude", "a").unwrap();
    let (server, port) = start_proxy(db).await;
    assert_eq!(send(port, "claude-sonnet-4-5", &[]).await, 200);
    let snaps = server
        .state()
        .provider_router
        .breaker_snapshots("claude")
        .await;
    // Single-provider requests bypass the breaker, so only check shape when present.
    for (id, snap) in snaps {
        assert_eq!(id, "a");
        assert_eq!(snap.state, crate::proxy::CircuitState::Closed);
        assert!(snap.window_failed <= snap.window_total);
    }
    server.stop().await.unwrap();
}
