#![allow(clippy::disallowed_methods)]
//! FEAT-09 smoke test: proxy takeover for OpenCode, Hermes and OpenClaw, end
//! to end (the OpenCode flow is described here; the other two mirror it).
//!
//! A fake OpenAI-compatible upstream, a real `opencode.json` written by
//! CC Switch, takeover switched on through `ProxyService`, then a client that
//! does exactly what OpenCode's `@ai-sdk/openai-compatible` provider does: read
//! the provider's `baseURL` / `apiKey` from the taken-over config and POST a
//! streaming chat completion to `<baseURL>/chat/completions`.
//!
//! The real OpenCode CLI is used too when `CC_SWITCH_SMOKE_OPENCODE` points at
//! an `opencode` binary (e.g. from `npm i opencode-ai`): it runs
//! `opencode run -m p1/fake-model …` against the same setup. Hermes and
//! OpenClaw have the same real-client switch (`CC_SWITCH_SMOKE_HERMES`,
//! `CC_SWITCH_SMOKE_OPENCLAW`).

use std::sync::{Arc, Mutex};

use axum::{routing::post, Json, Router};
use serde_json::{json, Value};

use cc_switch_lib::{AppType, Provider, ProviderService};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex, BlockOnExt};

const REPLY: &str = "SMOKE-OK from fake upstream";

type Seen = Arc<Mutex<Vec<(String, Option<String>, Value)>>>;

async fn start_upstream() -> (u16, Seen) {
    let seen: Seen = Arc::default();
    let log = seen.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(
            move |headers: axum::http::HeaderMap, Json(body): Json<Value>| {
                let log = log.clone();
                async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    log.lock()
                        .unwrap()
                        .push(("/v1/chat/completions".into(), auth, body.clone()));
                    let model = body["model"].clone();
                    let chunk = |delta: Value, finish: Value, usage: Option<Value>| {
                        let mut c = json!({
                            "id": "c1", "object": "chat.completion.chunk", "created": 1,
                            "model": model,
                            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]
                        });
                        if let Some(u) = usage {
                            c["usage"] = u;
                        }
                        format!("data: {c}\n\n")
                    };
                    let body = [
                        chunk(
                            json!({"role": "assistant", "content": REPLY}),
                            Value::Null,
                            None,
                        ),
                        chunk(
                            json!({}),
                            json!("stop"),
                            Some(json!({"prompt_tokens": 30, "completion_tokens": 5})),
                        ),
                        "data: [DONE]\n\n".to_string(),
                    ]
                    .concat();
                    (
                        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                        body,
                    )
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    (port, seen)
}

fn opencode_config_path(home: &std::path::Path) -> std::path::PathBuf {
    home.join(".config").join("opencode").join("opencode.json")
}

#[test]
fn opencode_takeover_smoke() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home().to_path_buf();
    std::env::remove_var("XDG_CONFIG_HOME");
    std::env::remove_var("OPENCODE_CONFIG");

    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let state = create_test_state().expect("state");
    let mut proxy_config = state.db.get_proxy_config().expect("proxy config");
    proxy_config.listen_port = 0;
    state
        .db
        .update_proxy_config(proxy_config)
        .expect("ephemeral port");

    let (upstream_port, seen) = rt.block_on(start_upstream());
    std::fs::create_dir_all(opencode_config_path(&home).parent().unwrap()).unwrap();
    std::fs::write(
        opencode_config_path(&home),
        "{\n  // kept across takeover\n  \"$schema\": \"https://opencode.ai/config.json\"\n}\n",
    )
    .unwrap();
    let provider = Provider::with_id(
        "p1".into(),
        "Fake".into(),
        json!({
            "npm": "@ai-sdk/openai-compatible",
            "name": "Fake",
            "options": {
                "baseURL": format!("http://127.0.0.1:{upstream_port}/v1"),
                "apiKey": "sk-smoke-real"
            },
            "models": { "fake-model": { "name": "Fake model" } }
        }),
        None,
    );
    ProviderService::add(&state, AppType::OpenCode, provider, true).expect("add provider");
    let original = std::fs::read_to_string(opencode_config_path(&home)).unwrap();

    rt.block_on(state.proxy_service.set_takeover_for_app("opencode", true))
        .expect("enable takeover");

    // What OpenCode reads: the provider now points at the proxy with a placeholder key.
    let taken: Value =
        json5::from_str(&std::fs::read_to_string(opencode_config_path(&home)).unwrap()).unwrap();
    let options = &taken["provider"]["p1"]["options"];
    let base_url = options["baseURL"].as_str().expect("baseURL").to_string();
    let api_key = options["apiKey"].as_str().expect("apiKey").to_string();
    assert!(base_url.contains("/opencode/p/p1"), "{base_url}");
    assert_ne!(
        api_key, "sk-smoke-real",
        "real key must not stay in the file"
    );

    // The fake client: @ai-sdk/openai-compatible → POST {baseURL}/chat/completions.
    let text = rt.block_on(async {
        reqwest::Client::new()
            .post(format!("{base_url}/chat/completions"))
            .bearer_auth(&api_key)
            .json(&json!({
                "model": "fake-model",
                "messages": [{"role": "user", "content": "say hi"}],
                "stream": true,
                "stream_options": {"include_usage": true}
            }))
            .send()
            .await
            .expect("send")
            .text()
            .await
            .expect("body")
    });
    assert!(text.contains(REPLY), "{text}");
    {
        let seen = seen.lock().unwrap();
        let (path, auth, body) = seen.last().expect("upstream reached");
        assert_eq!(path, "/v1/chat/completions");
        assert_eq!(auth.as_deref(), Some("Bearer sk-smoke-real"));
        assert_eq!(body["model"], "fake-model");
    }

    // The real OpenCode CLI, when available.
    match std::env::var_os("CC_SWITCH_SMOKE_OPENCODE") {
        Some(bin) => {
            let before = seen.lock().unwrap().len();
            let out = std::process::Command::new(bin)
                .args(["run", "-m", "p1/fake-model", "say hi"])
                .env("HOME", &home)
                .env_remove("XDG_CONFIG_HOME")
                .env_remove("OPENCODE_CONFIG")
                .current_dir(&home)
                .output()
                .expect("run opencode");
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stdout.contains(REPLY) || stderr.contains(REPLY),
                "opencode did not print the upstream reply\nstdout: {stdout}\nstderr: {stderr}"
            );
            let seen = seen.lock().unwrap();
            assert!(seen.len() > before, "opencode reached the upstream");
            assert_eq!(
                seen.last().unwrap().1.as_deref(),
                Some("Bearer sk-smoke-real")
            );
        }
        None => eprintln!(
            "CC_SWITCH_SMOKE_OPENCODE not set: real OpenCode client not exercised (fake client only)"
        ),
    }

    rt.block_on(state.proxy_service.set_takeover_for_app("opencode", false))
        .expect("disable takeover");
    assert_eq!(
        std::fs::read_to_string(opencode_config_path(&home)).unwrap(),
        original,
        "release restores the file byte for byte"
    );
    rt.block_on(state.proxy_service.stop()).ok();
}

/// Same for Hermes (`custom_providers` with `api_mode: chat_completions`).
/// The real client runs when `CC_SWITCH_SMOKE_HERMES` points at a `hermes`
/// binary (`pip install hermes-agent`): `hermes -z "say hi"`.
#[test]
fn hermes_takeover_smoke() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home().to_path_buf();
    // The platform default differs (%LOCALAPPDATA%\hermes on Windows); pin it.
    let hermes_dir = home.join(".hermes");
    std::env::set_var("HERMES_HOME", &hermes_dir);
    let config_path = hermes_dir.join("config.yaml");

    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let state = create_test_state().expect("state");
    let mut proxy_config = state.db.get_proxy_config().expect("proxy config");
    proxy_config.listen_port = 0;
    state
        .db
        .update_proxy_config(proxy_config)
        .expect("ephemeral port");

    let (upstream_port, seen) = rt.block_on(start_upstream());
    std::fs::create_dir_all(&hermes_dir).unwrap();
    std::fs::write(
        &config_path,
        "# kept across takeover\nagent:\n  max_turns: 3\n",
    )
    .unwrap();
    let provider = Provider::with_id(
        "p1".into(),
        "p1".into(),
        json!({
            "name": "p1",
            "base_url": format!("http://127.0.0.1:{upstream_port}/v1"),
            "api_key": "sk-hermes-real",
            "api_mode": "chat_completions",
            "model": "fake-model"
        }),
        None,
    );
    ProviderService::add(&state, AppType::Hermes, provider, true).expect("add provider");
    ProviderService::switch(&state, AppType::Hermes, "p1")
        .wait()
        .expect("make p1 the Hermes default");
    let original = std::fs::read_to_string(&config_path).unwrap();

    rt.block_on(state.proxy_service.set_takeover_for_app("hermes", true))
        .expect("enable takeover");

    let taken: serde_yaml::Value =
        serde_yaml::from_str(&std::fs::read_to_string(&config_path).unwrap()).unwrap();
    let entry = taken["custom_providers"]
        .as_sequence()
        .and_then(|list| list.iter().find(|p| p["name"].as_str() == Some("p1")))
        .expect("p1 entry");
    let base_url = entry["base_url"].as_str().expect("base_url").to_string();
    let api_key = entry["api_key"].as_str().expect("api_key").to_string();
    assert!(base_url.contains("/hermes/p/p1"), "{base_url}");
    assert_ne!(api_key, "sk-hermes-real");

    let text = rt.block_on(async {
        reqwest::Client::new()
            .post(format!("{base_url}/chat/completions"))
            .bearer_auth(&api_key)
            .json(&json!({
                "model": "fake-model",
                "messages": [{"role": "user", "content": "say hi"}],
                "stream": true
            }))
            .send()
            .await
            .expect("send")
            .text()
            .await
            .expect("body")
    });
    assert!(text.contains(REPLY), "{text}");
    assert_eq!(
        seen.lock().unwrap().last().unwrap().1.as_deref(),
        Some("Bearer sk-hermes-real")
    );

    match std::env::var_os("CC_SWITCH_SMOKE_HERMES") {
        Some(bin) => {
            let before = seen.lock().unwrap().len();
            let out = std::process::Command::new(bin)
                .args(["-z", "say hi"])
                .env("HOME", &home)
                .env("HERMES_HOME", &hermes_dir)
                .current_dir(&home)
                .output()
                .expect("run hermes");
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stdout.contains(REPLY) || stderr.contains(REPLY),
                "hermes did not print the upstream reply\nstdout: {stdout}\nstderr: {stderr}"
            );
            let seen = seen.lock().unwrap();
            assert!(seen.len() > before, "hermes reached the upstream");
            assert_eq!(
                seen.last().unwrap().1.as_deref(),
                Some("Bearer sk-hermes-real")
            );
        }
        None => eprintln!(
            "CC_SWITCH_SMOKE_HERMES not set: real Hermes client not exercised (fake client only)"
        ),
    }

    rt.block_on(state.proxy_service.set_takeover_for_app("hermes", false))
        .expect("disable takeover");
    let released = std::fs::read_to_string(&config_path).unwrap();
    // Hermes may write its own state into config.yaml while it runs; the
    // provider entry must point at the real upstream again either way.
    let released_yaml: serde_yaml::Value = serde_yaml::from_str(&released).unwrap();
    let entry = released_yaml["custom_providers"]
        .as_sequence()
        .and_then(|list| list.iter().find(|p| p["name"].as_str() == Some("p1")))
        .expect("p1 entry after release");
    assert_eq!(entry["api_key"].as_str(), Some("sk-hermes-real"));
    if std::env::var_os("CC_SWITCH_SMOKE_HERMES").is_none() {
        assert_eq!(
            released, original,
            "release restores the file byte for byte"
        );
    }
    rt.block_on(state.proxy_service.stop()).ok();
}

/// Same for OpenClaw (`models.providers.<id>` with `api: openai-completions`).
/// The real client runs when `CC_SWITCH_SMOKE_OPENCLAW` points at an
/// `openclaw` binary (`npm i openclaw`; it needs Node >= 24.16 on `PATH`):
/// `openclaw agent --local --message "say hi" --model p1/fake-model`.
#[test]
fn openclaw_takeover_smoke() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home().to_path_buf();
    std::env::remove_var("OPENCLAW_STATE_DIR");
    std::env::remove_var("OPENCLAW_CONFIG_PATH");
    let openclaw_dir = home.join(".openclaw");
    let config_path = openclaw_dir.join("openclaw.json");

    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let state = create_test_state().expect("state");
    let mut proxy_config = state.db.get_proxy_config().expect("proxy config");
    proxy_config.listen_port = 0;
    state
        .db
        .update_proxy_config(proxy_config)
        .expect("ephemeral port");

    let (upstream_port, seen) = rt.block_on(start_upstream());
    std::fs::create_dir_all(&openclaw_dir).unwrap();
    std::fs::write(
        &config_path,
        "{\n  // kept across takeover\n  models: { mode: \"merge\", providers: {} },\n}\n",
    )
    .unwrap();
    let provider = Provider::with_id(
        "p1".into(),
        "Fake".into(),
        json!({
            "baseUrl": format!("http://127.0.0.1:{upstream_port}/v1"),
            "apiKey": "sk-claw-real",
            "api": "openai-completions",
            "models": [{ "id": "fake-model", "name": "Fake model" }]
        }),
        None,
    );
    ProviderService::add(&state, AppType::OpenClaw, provider, true).expect("add provider");
    let original = std::fs::read_to_string(&config_path).unwrap();

    rt.block_on(state.proxy_service.set_takeover_for_app("openclaw", true))
        .expect("enable takeover");

    let taken: Value = json5::from_str(&std::fs::read_to_string(&config_path).unwrap()).unwrap();
    let entry = &taken["models"]["providers"]["p1"];
    let base_url = entry["baseUrl"].as_str().expect("baseUrl").to_string();
    let api_key = entry["apiKey"].as_str().expect("apiKey").to_string();
    assert!(base_url.contains("/openclaw/p/p1"), "{base_url}");
    assert_ne!(
        api_key, "sk-claw-real",
        "real key must not stay in the file"
    );

    // The fake client: openai-completions → POST {baseUrl}/chat/completions.
    let text = rt.block_on(async {
        reqwest::Client::new()
            .post(format!("{base_url}/chat/completions"))
            .bearer_auth(&api_key)
            .json(&json!({
                "model": "fake-model",
                "messages": [{"role": "user", "content": "say hi"}],
                "stream": true
            }))
            .send()
            .await
            .expect("send")
            .text()
            .await
            .expect("body")
    });
    assert!(text.contains(REPLY), "{text}");
    assert_eq!(
        seen.lock().unwrap().last().unwrap().1.as_deref(),
        Some("Bearer sk-claw-real")
    );

    match std::env::var_os("CC_SWITCH_SMOKE_OPENCLAW") {
        Some(bin) => {
            let before = seen.lock().unwrap().len();
            let out = std::process::Command::new(bin)
                .args([
                    "agent",
                    "--local",
                    "--message",
                    "say hi",
                    "--model",
                    "p1/fake-model",
                ])
                .env("HOME", &home)
                .env_remove("OPENCLAW_STATE_DIR")
                .env_remove("OPENCLAW_CONFIG_PATH")
                .current_dir(&home)
                .output()
                .expect("run openclaw");
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stdout.contains(REPLY) || stderr.contains(REPLY),
                "openclaw did not print the upstream reply\nstdout: {stdout}\nstderr: {stderr}"
            );
            let seen = seen.lock().unwrap();
            assert!(seen.len() > before, "openclaw reached the upstream");
            assert_eq!(
                seen.last().unwrap().1.as_deref(),
                Some("Bearer sk-claw-real")
            );
        }
        None => eprintln!(
            "CC_SWITCH_SMOKE_OPENCLAW not set: real OpenClaw client not exercised (fake client only)"
        ),
    }

    rt.block_on(state.proxy_service.set_takeover_for_app("openclaw", false))
        .expect("disable takeover");
    assert_eq!(
        std::fs::read_to_string(&config_path).unwrap(),
        original,
        "release restores the file byte for byte"
    );
    rt.block_on(state.proxy_service.stop()).ok();
}
