//! Passthrough routes for additive apps (RT-01), their per-provider
//! fallback (RT-02) and declarative apps (CA-18).

use super::*;
use crate::proxy::passthrough::PassthroughEntry;

/// A harness whose proxy is not started yet: the test writes live files
/// and passthrough settings first, then calls [`boot`].
fn prepare(app: &str, providers: &[(&str, Value)]) -> (TestHome, Arc<Database>) {
    let home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    for (id, settings) in providers {
        let provider = Provider::with_id(id.to_string(), id.to_uppercase(), settings.clone(), None);
        db.save_provider(app, &provider).unwrap();
    }
    (home, db)
}

async fn boot(home: TestHome, db: Arc<Database>) -> Harness {
    let mut cfg = db.get_proxy_config().await.unwrap();
    cfg.listen_port = 0;
    db.update_proxy_config(cfg).await.unwrap();
    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start proxy");
    Harness {
        _home: home,
        db,
        service,
        base: format!("http://127.0.0.1:{}", info.port),
        client: reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap(),
    }
}

fn opt_in(db: &Database, app: &str, ids: &[&str]) {
    let mut s = crate::proxy::passthrough::PassthroughSettings::default();
    for id in ids {
        s.providers.insert(
            id.to_string(),
            PassthroughEntry {
                takeover: true,
                fallbacks: vec![],
            },
        );
    }
    s.save(db, app).unwrap();
}

fn write(path: &std::path::Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// `(app_type, provider_id)` of every usage row, once `n` exist.
async fn usage_rows(db: &Database, n: usize) -> Vec<(String, String)> {
    wait_for(|| {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT app_type, provider_id FROM proxy_request_logs ORDER BY created_at")
            .unwrap();
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        (rows.len() >= n).then_some(rows)
    })
    .await
}

fn opencode_live(url: &str) -> String {
    format!(
        r#"{{
  // hand-edited: comments and key order must survive the takeover
  "$schema": "https://opencode.ai/config.json",
  "provider": {{
    "a1": {{ "npm": "@ai-sdk/anthropic",
            "options": {{ "baseURL": "{url}/v1", "apiKey": "key-a1" }} }},
    "other": {{ "npm": "@ai-sdk/openai-compatible", "options": {{ "baseURL": "https://other.example/v1" }} }}
  }},
  "theme": "dark"
}}
"#
    )
}

/// RT-01 (Anthropic): an opted-in OpenCode provider is pointed at
/// `/opencode/<id>`; requests are forwarded to its own base URL with its own
/// key, logged as `opencode`, and stopping the proxy restores the
/// hand-edited file byte for byte.
#[tokio::test]
#[serial]
async fn opencode_anthropic_passthrough_logs_usage_and_restores_exactly() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("hi")));
    let url = upstream.clone().serve().await;
    let (home, db) = prepare(
        "opencode",
        &[
            (
                "a1",
                json!({"npm": "@ai-sdk/anthropic",
                       "options": {"baseURL": format!("{url}/v1"), "apiKey": "key-a1"}}),
            ),
            (
                "other",
                json!({"npm": "@ai-sdk/openai-compatible",
                       "options": {"baseURL": "https://other.example/v1"}}),
            ),
        ],
    );
    let path = crate::opencode_config::get_opencode_config_path();
    let original = opencode_live(&url);
    write(&path, &original);
    opt_in(&db, "opencode", &["a1"]);
    let h = boot(home, db).await;

    let live = crate::opencode_config::get_providers().unwrap();
    assert_eq!(
        live["a1"]["options"]["baseURL"],
        format!("{}/opencode/a1", h.base)
    );
    assert_eq!(
        live["a1"]["options"]["apiKey"], "key-a1",
        "only the base URL changes"
    );
    assert_eq!(
        live["other"]["options"]["baseURL"],
        "https://other.example/v1"
    );

    let resp = h
        .post(
            "/opencode/a1/messages",
            SIMPLE_REQUEST,
            &[
                ("x-api-key", "client-key"),
                ("anthropic-version", "2023-06-01"),
            ],
        )
        .await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.json::<Value>().await.unwrap()["content"][0]["text"],
        "hi"
    );
    assert_eq!(
        upstream.last_path.lock().unwrap().as_deref(),
        Some("/v1/messages")
    );
    let sent = upstream.last_headers.lock().unwrap().clone().unwrap();
    assert_eq!(sent["x-api-key"], "key-a1");
    assert_eq!(
        usage_rows(&h.db, 1).await,
        vec![("opencode".to_string(), "a1".to_string())]
    );

    h.service.stop().await.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert!(h
        .db
        .get_live_backup("passthrough:opencode")
        .await
        .unwrap()
        .is_none());
}

/// RT-01: a live config edited while taken over keeps the edits; only the
/// base URL that still points at the proxy is set back.
#[tokio::test]
#[serial]
async fn edited_live_config_keeps_user_changes_on_restore() {
    let (home, db) = prepare(
        "opencode",
        &[(
            "a1",
            json!({"npm": "@ai-sdk/anthropic",
                   "options": {"baseURL": "https://api.example.com/v1", "apiKey": "k"}}),
        )],
    );
    let path = crate::opencode_config::get_opencode_config_path();
    write(&path, &opencode_live("https://api.example.com"));
    opt_in(&db, "opencode", &["a1"]);
    let h = boot(home, db).await;

    let mut config = crate::opencode_config::read_opencode_config().unwrap();
    config["theme"] = json!("light");
    crate::opencode_config::write_opencode_config(&config).unwrap();

    h.service.stop().await.unwrap();
    let after = crate::opencode_config::read_opencode_config().unwrap();
    assert_eq!(after["theme"], "light", "the user's edit survives");
    assert_eq!(
        after["provider"]["a1"]["options"]["baseURL"],
        "https://api.example.com/v1"
    );
}

/// RT-01 (OpenAI chat): a Hermes provider in `config.yaml` (comments kept on
/// restore).
#[tokio::test]
#[serial]
async fn hermes_openai_chat_passthrough_logs_usage_and_restores_exactly() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(
        200,
        json!({
            "id": "c1", "object": "chat.completion", "model": "gpt-test",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"},
                         "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 5, "completion_tokens": 2, "total_tokens": 7}
        }),
    ));
    let url = upstream.clone().serve().await;
    let (home, db) = prepare(
        "hermes",
        &[(
            "h1",
            json!({"base_url": format!("{url}/v1"), "api_key": "key-h1",
                   "api_mode": "chat_completions"}),
        )],
    );
    let path = crate::hermes_config::get_hermes_config_path();
    let original = format!(
        "# my hermes setup\nmodel:\n  default: gpt-test  # keep\ncustom_providers:\n  - name: h1\n    base_url: {url}/v1\n    api_key: key-h1\n    api_mode: chat_completions\n"
    );
    write(&path, &original);
    opt_in(&db, "hermes", &["h1"]);
    let h = boot(home, db).await;

    let live = crate::hermes_config::get_provider("h1").unwrap().unwrap();
    assert_eq!(live["base_url"], format!("{}/hermes/h1", h.base));

    let resp = h
        .post(
            "/hermes/h1/chat/completions",
            r#"{"model":"gpt-test","messages":[{"role":"user","content":"hi"}]}"#,
            &[("authorization", "Bearer key-h1")],
        )
        .await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        upstream.last_path.lock().unwrap().as_deref(),
        Some("/v1/chat/completions")
    );
    let sent = upstream.last_headers.lock().unwrap().clone().unwrap();
    assert_eq!(sent["authorization"], "Bearer key-h1");
    assert_eq!(
        usage_rows(&h.db, 1).await,
        vec![("hermes".to_string(), "h1".to_string())]
    );

    h.service.stop().await.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
}

/// RT-01 (Google): an OpenClaw `google-generative-ai` provider; the model
/// comes from the path and the query string is kept.
#[tokio::test]
#[serial]
async fn openclaw_gemini_passthrough_logs_usage_and_restores_exactly() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(
        200,
        json!({
            "candidates": [{"content": {"role": "model", "parts": [{"text": "ok"}]},
                            "finishReason": "STOP"}],
            "usageMetadata": {"promptTokenCount": 5, "candidatesTokenCount": 2,
                              "totalTokenCount": 7},
            "modelVersion": "gemini-test"
        }),
    ));
    let url = upstream.clone().serve().await;
    let (home, db) = prepare(
        "openclaw",
        &[(
            "g1",
            json!({"baseUrl": format!("{url}/v1beta"), "apiKey": "key-g1",
                   "api": "google-generative-ai", "models": []}),
        )],
    );
    let path = crate::openclaw_config::get_openclaw_config_path();
    let original = format!(
        "{{\n  // OpenClaw config\n  models: {{\n    mode: \"merge\",\n    providers: {{\n      g1: {{ baseUrl: \"{url}/v1beta\", apiKey: \"key-g1\", api: \"google-generative-ai\", models: [] }},\n    }},\n  }},\n}}\n"
    );
    write(&path, &original);
    opt_in(&db, "openclaw", &["g1"]);
    let h = boot(home, db).await;

    let live = crate::openclaw_config::get_provider("g1").unwrap().unwrap();
    assert_eq!(live["baseUrl"], format!("{}/openclaw/g1", h.base));

    let resp = h
        .post(
            "/openclaw/g1/models/gemini-test:generateContent?alt=json",
            r#"{"contents":[{"role":"user","parts":[{"text":"hi"}]}]}"#,
            &[("x-goog-api-key", "key-g1")],
        )
        .await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        upstream.last_path.lock().unwrap().as_deref(),
        Some("/v1beta/models/gemini-test:generateContent?alt=json")
    );
    let sent = upstream.last_headers.lock().unwrap().clone().unwrap();
    assert_eq!(sent["x-goog-api-key"], "key-g1");
    assert_eq!(
        usage_rows(&h.db, 1).await,
        vec![("openclaw".to_string(), "g1".to_string())]
    );

    h.service.stop().await.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
}

/// RT-02: the primary keeps answering 503; each request falls back to the
/// same-protocol fallback, the primary's breaker opens after its failure
/// threshold and is then skipped. Usage rows name the serving provider.
#[tokio::test]
#[serial]
async fn additive_fallback_serves_when_primary_breaker_opens() {
    let primary = MockUpstream::default();
    primary.always(MockResponse::Json(
        503,
        json!({"error": {"message": "down"}}),
    ));
    let primary_url = primary.clone().serve().await;
    let fallback = MockUpstream::default();
    fallback.always(MockResponse::Json(
        200,
        json!({"id": "c", "object": "chat.completion", "model": "m",
               "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"},
                            "finish_reason": "stop"}],
               "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}}),
    ));
    let fallback_url = fallback.clone().serve().await;
    let compat = |url: &str, key: &str| {
        json!({"npm": "@ai-sdk/openai-compatible",
               "options": {"baseURL": format!("{url}/v1"), "apiKey": key}})
    };
    let (home, db) = prepare(
        "opencode",
        &[
            ("p1", compat(&primary_url, "k1")),
            ("p2", compat(&fallback_url, "k2")),
            (
                "anth",
                json!({"npm": "@ai-sdk/anthropic", "options": {"apiKey": "k3"}}),
            ),
        ],
    );
    let h = boot(home, db).await;
    // Another protocol is refused as a fallback.
    assert!(h
        .service
        .set_passthrough_provider(
            "opencode",
            "p1",
            PassthroughEntry {
                takeover: false,
                fallbacks: vec!["anth".into()],
            },
        )
        .await
        .is_err());
    h.service
        .set_passthrough_provider(
            "opencode",
            "p1",
            PassthroughEntry {
                takeover: false,
                fallbacks: vec!["p2".into()],
            },
        )
        .await
        .unwrap();
    let threshold =
        h.db.get_proxy_config_for_app("opencode")
            .await
            .unwrap()
            .circuit_failure_threshold as usize;

    let requests = threshold + 2;
    for _ in 0..requests {
        let resp = h
            .post(
                "/opencode/p1/chat/completions",
                r#"{"model":"m","messages":[{"role":"user","content":"hi"}]}"#,
                &[],
            )
            .await;
        assert_eq!(resp.status(), 200);
    }
    assert_eq!(
        primary.hits(),
        threshold,
        "skipped once the breaker is open"
    );
    assert_eq!(fallback.hits(), requests);
    let stats = h
        .service
        .circuit_breaker_stats("p1", "opencode")
        .await
        .unwrap();
    assert_eq!(stats.state, crate::proxy::CircuitState::Open);
    let rows = usage_rows(&h.db, requests).await;
    assert!(rows
        .iter()
        .all(|(app, provider)| app == "opencode" && provider == "p2"));
    h.shutdown().await;
}

/// CA-18: Qwen Code's current provider is routed through
/// `/x/qwen-code/<id>`; usage is logged as `qwen-code` and the `.env` file
/// (with the user's own lines) is restored byte for byte.
#[tokio::test]
#[serial]
async fn qwen_code_requests_are_logged_as_qwen_code() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(
        200,
        json!({"id": "c", "object": "chat.completion", "model": "qwen3-coder-plus",
               "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"},
                            "finish_reason": "stop"}],
               "usage": {"prompt_tokens": 4, "completion_tokens": 2, "total_tokens": 6}}),
    ));
    let url = upstream.clone().serve().await;
    let (home, db) = prepare("claude", &[]);
    let provider = crate::services::declarative_apps::DeclarativeProvider {
        id: "q1".into(),
        name: "Bailian".into(),
        values: [
            ("apiKey".to_string(), "key-q1".to_string()),
            ("baseUrl".to_string(), format!("{url}/v1")),
            ("model".to_string(), "qwen3-coder-plus".to_string()),
        ]
        .into_iter()
        .collect(),
    };
    crate::services::declarative_apps::save_provider(&db, "qwen-code", provider).unwrap();
    crate::services::declarative_apps::switch_provider(&db, "qwen-code", "q1").unwrap();
    let env_path = crate::config::get_home_dir().join(".qwen").join(".env");
    let original = format!(
        "# my own notes\nOTHER_TOOL_TOKEN=abc\n{}",
        std::fs::read_to_string(&env_path).unwrap()
    );
    write(&env_path, &original);
    let settings_path = crate::config::get_home_dir()
        .join(".qwen")
        .join("settings.json");
    let original_settings = std::fs::read_to_string(&settings_path).unwrap();

    let h = boot(home, db).await;
    h.service
        .set_declarative_passthrough("qwen-code", true)
        .await
        .unwrap();
    let env = std::fs::read_to_string(&env_path).unwrap();
    let route = format!("{}/x/qwen-code/q1", h.base);
    assert!(env.contains(&route), "{env}");
    assert!(env.contains("OTHER_TOOL_TOKEN=abc"));

    let resp = h
        .post(
            "/x/qwen-code/q1/chat/completions",
            r#"{"model":"qwen3-coder-plus","messages":[{"role":"user","content":"hi"}]}"#,
            &[("authorization", "Bearer key-q1")],
        )
        .await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        upstream.last_path.lock().unwrap().as_deref(),
        Some("/v1/chat/completions")
    );
    assert_eq!(
        usage_rows(&h.db, 1).await,
        vec![("qwen-code".to_string(), "q1".to_string())]
    );

    h.service.stop().await.unwrap();
    assert_eq!(std::fs::read_to_string(&env_path).unwrap(), original);
    assert_eq!(
        std::fs::read_to_string(&settings_path).unwrap(),
        original_settings
    );
}
