//! Local model runtimes: Ollama, LM Studio and llama.cpp (PL-07).
//!
//! * **Discovery** probes each runtime's default port on 127.0.0.1 with a
//!   200 ms budget (all in parallel, never at startup) and lists the models
//!   via `GET /v1/models` (Ollama also `GET /api/tags`).
//! * **One-click providers**: [`build_provider`] turns a detected model into
//!   a Claude or Codex provider. Claude Code speaks Anthropic, so the provider
//!   uses `apiFormat = openai_chat` and the proxy converts the protocol; Codex
//!   providers use the Responses wire API directly and fall back to the
//!   proxy's Responses → Chat conversion.
//! * **Zero cost**: the providers carry `costMultiplier = 0`, and the health
//!   probe ([`probe`]) is a credential-less `GET /v1/models`, which never
//!   runs a model.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::{Provider, ProviderMeta};

/// Per-runtime detection budget (the ticket requires < 300 ms).
pub const DETECT_TIMEOUT: Duration = Duration::from_millis(200);
/// Budget for an explicit health probe of a configured server.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
/// Placeholder key: local servers ignore it, but the CLIs and the proxy
/// expect one.
pub const LOCAL_API_KEY: &str = "local";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub enum LocalRuntime {
    Ollama,
    Lmstudio,
    Llamacpp,
}

impl LocalRuntime {
    pub const ALL: [LocalRuntime; 3] = [Self::Ollama, Self::Lmstudio, Self::Llamacpp];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::Lmstudio => "LM Studio",
            Self::Llamacpp => "llama.cpp",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Self::Ollama => 11434,
            Self::Lmstudio => 1234,
            Self::Llamacpp => 8080,
        }
    }

    pub fn default_base_url(self) -> String {
        format!("http://127.0.0.1:{}", self.default_port())
    }
}

/// A reachable local server and its models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct LocalServer {
    pub runtime: LocalRuntime,
    pub label: String,
    pub base_url: String,
    pub models: Vec<String>,
    pub latency_ms: u32,
}

/// Shared plain-HTTP client (building one per probe costs more than the
/// detection budget). Local servers never go through a system / global proxy;
/// timeouts are applied per request.
fn client() -> Option<&'static reqwest::Client> {
    static CLIENT: std::sync::OnceLock<Option<reqwest::Client>> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| reqwest::Client::builder().no_proxy().build().ok())
        .as_ref()
}

/// Model ids from an OpenAI `/v1/models` or Ollama `/api/tags` body.
pub fn parse_models(body: &Value) -> Option<Vec<String>> {
    let (list, key) = if let Some(data) = body.get("data").and_then(Value::as_array) {
        (data, "id")
    } else {
        (body.get("models").and_then(Value::as_array)?, "name")
    };
    let mut models: Vec<String> = list
        .iter()
        .filter_map(|m| m.get(key).and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    models.sort();
    models.dedup();
    Some(models)
}

async fn fetch_models(
    client: &reqwest::Client,
    url: &str,
    timeout: Duration,
) -> Option<Vec<String>> {
    let resp = client.get(url).timeout(timeout).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    parse_models(&resp.json::<Value>().await.ok()?)
}

/// Zero-cost health probe: list the models of the server at `base_url`.
/// `None` when nothing answers like a model server within `timeout`.
pub async fn probe(
    runtime: LocalRuntime,
    base_url: &str,
    timeout: Duration,
) -> Option<LocalServer> {
    let started = Instant::now();
    let client = client()?;
    let base = base_url.trim_end_matches('/').trim_end_matches("/v1");
    let deadline = async {
        let mut models = fetch_models(client, &format!("{base}/v1/models"), timeout).await;
        if models.is_none() && runtime == LocalRuntime::Ollama {
            let left = timeout.saturating_sub(started.elapsed());
            models = fetch_models(client, &format!("{base}/api/tags"), left).await;
        }
        models
    };
    let models = tokio::time::timeout(timeout, deadline).await.ok()??;
    Some(LocalServer {
        runtime,
        label: runtime.label().to_string(),
        base_url: base.to_string(),
        models,
        latency_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
    })
}

/// Probe every runtime on its default port, in parallel.
pub async fn discover() -> Vec<LocalServer> {
    discover_at(
        LocalRuntime::ALL
            .iter()
            .map(|r| (*r, r.default_base_url()))
            .collect(),
        DETECT_TIMEOUT,
    )
    .await
}

/// [`discover`] against explicit addresses (tests use mock servers).
pub async fn discover_at(
    targets: Vec<(LocalRuntime, String)>,
    timeout: Duration,
) -> Vec<LocalServer> {
    let probes = targets
        .into_iter()
        .map(|(runtime, url)| async move { probe(runtime, &url, timeout).await });
    futures::future::join_all(probes)
        .await
        .into_iter()
        .flatten()
        .collect()
}

/// A provider for `app` that uses `model` on the server at `base_url`.
pub fn build_provider(
    app: &AppType,
    runtime: LocalRuntime,
    base_url: &str,
    model: &str,
) -> Result<Provider, AppError> {
    let model = model.trim();
    if model.is_empty() {
        return Err(AppError::InvalidInput("model is required".into()));
    }
    let base = base_url
        .trim()
        .trim_end_matches('/')
        .trim_end_matches("/v1");
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err(AppError::InvalidInput(format!(
            "invalid base URL: {base_url}"
        )));
    }
    let settings = match app {
        AppType::Claude => json!({
            "env": {
                "ANTHROPIC_BASE_URL": base,
                "ANTHROPIC_AUTH_TOKEN": LOCAL_API_KEY,
                "ANTHROPIC_MODEL": model,
                "ANTHROPIC_DEFAULT_HAIKU_MODEL": model,
                "ANTHROPIC_DEFAULT_SONNET_MODEL": model,
                "ANTHROPIC_DEFAULT_OPUS_MODEL": model,
            }
        }),
        AppType::Codex => {
            let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
            let config = format!(
                "model_provider = \"local\"\nmodel = {}\n\n[model_providers.local]\nname = {}\nbase_url = {}\nwire_api = \"responses\"\nrequires_openai_auth = true\n",
                q(model),
                q(runtime.label()),
                q(&format!("{base}/v1")),
            );
            json!({ "auth": { "OPENAI_API_KEY": LOCAL_API_KEY }, "config": config })
        }
        other => {
            return Err(AppError::InvalidInput(format!(
                "local models are not supported for {}",
                other.as_str()
            )))
        }
    };
    let mut provider = Provider::with_id(
        uuid::Uuid::new_v4().to_string(),
        format!("{} · {model}", runtime.label()),
        settings,
        None,
    );
    provider.category = Some("custom".into());
    provider.notes = Some(format!("Local model server ({base})"));
    provider.meta = Some(ProviderMeta {
        // Claude clients need the proxy's Anthropic → Chat conversion; Codex
        // goes Responses → Chat through the proxy when taken over.
        api_format: Some("openai_chat".into()),
        cost_multiplier: Some("0".into()),
        ..Default::default()
    });
    Ok(provider)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;

    async fn serve(router: axum::Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        format!("http://{addr}")
    }

    #[test]
    fn parses_openai_and_ollama_model_lists() {
        let openai = json!({"object": "list", "data": [{"id": "qwen"}, {"id": "llama"}]});
        assert_eq!(parse_models(&openai).unwrap(), vec!["llama", "qwen"]);
        let ollama = json!({"models": [{"name": "llama3.2:latest"}]});
        assert_eq!(parse_models(&ollama).unwrap(), vec!["llama3.2:latest"]);
        assert!(parse_models(&json!({"hello": 1})).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn discovers_mock_servers_and_skips_dead_ports() {
        assert!(client().is_some());
        let lmstudio = serve(axum::Router::new().route(
            "/v1/models",
            get(|| async { axum::Json(json!({"data": [{"id": "qwen2.5-7b"}]})) }),
        ))
        .await;
        // Ollama without the OpenAI endpoint: falls back to /api/tags.
        let ollama = serve(axum::Router::new().route(
            "/api/tags",
            get(|| async { axum::Json(json!({"models": [{"name": "llama3.2"}]})) }),
        ))
        .await;
        // Something else on the llama.cpp port: not a model server.
        let other = serve(axum::Router::new().route("/", get(|| async { "hello" }))).await;
        // A port that never answers in time.
        let slow = serve(axum::Router::new().route(
            "/v1/models",
            get(|| async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                axum::Json(json!({"data": []}))
            }),
        ))
        .await;

        let started = Instant::now();
        let found = discover_at(
            vec![
                (LocalRuntime::Lmstudio, lmstudio.clone()),
                (LocalRuntime::Ollama, ollama.clone()),
                (LocalRuntime::Llamacpp, other),
                (LocalRuntime::Llamacpp, slow),
                (LocalRuntime::Ollama, "http://127.0.0.1:9".into()),
            ],
            DETECT_TIMEOUT,
        )
        .await;
        assert!(
            started.elapsed() < Duration::from_millis(300),
            "detection took {:?}",
            started.elapsed()
        );
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].runtime, LocalRuntime::Lmstudio);
        assert_eq!(found[0].models, vec!["qwen2.5-7b"]);
        assert_eq!(found[0].base_url, lmstudio);
        assert_eq!(found[1].models, vec!["llama3.2"]);
    }

    #[test]
    fn providers_are_zero_cost_and_use_the_proxy_conversion() {
        let p = build_provider(
            &AppType::Claude,
            LocalRuntime::Ollama,
            "http://127.0.0.1:11434/v1/",
            "llama3.2",
        )
        .unwrap();
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "http://127.0.0.1:11434"
        );
        assert_eq!(p.settings_config["env"]["ANTHROPIC_MODEL"], "llama3.2");
        let meta = p.meta.as_ref().unwrap();
        assert_eq!(meta.api_format.as_deref(), Some("openai_chat"));
        assert_eq!(meta.cost_multiplier.as_deref(), Some("0"));

        let c = build_provider(
            &AppType::Codex,
            LocalRuntime::Lmstudio,
            "http://127.0.0.1:1234",
            "qwen",
        )
        .unwrap();
        let config = c.settings_config["config"].as_str().unwrap();
        assert!(
            config.contains("base_url = \"http://127.0.0.1:1234/v1\""),
            "{config}"
        );
        assert!(
            crate::proxy::providers::should_convert_codex_responses_to_chat(&c, "/v1/responses")
        );

        assert!(build_provider(&AppType::Gemini, LocalRuntime::Ollama, "http://x", "m").is_err());
        assert!(build_provider(&AppType::Claude, LocalRuntime::Ollama, "ftp://x", "m").is_err());
        assert!(build_provider(&AppType::Claude, LocalRuntime::Ollama, "http://x", " ").is_err());
    }
}
