//! Passthrough routes for additive and declarative apps (RT-01, RT-02, CA-18).

#[allow(unused_imports)]
use super::*;
use crate::provider::Provider;
use crate::proxy::passthrough::{self, PassthroughSettings, Protocol, Upstream};
use axum::extract::Path;

/// `/<opencode|openclaw|hermes>/<provider-id>/<rest>`.
pub async fn handle_opencode_passthrough(
    State(state): State<ProxyState>,
    Path((provider_id, rest)): Path<(String, String)>,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    handle_additive(state, AppType::OpenCode, provider_id, rest, request).await
}

pub async fn handle_openclaw_passthrough(
    State(state): State<ProxyState>,
    Path((provider_id, rest)): Path<(String, String)>,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    handle_additive(state, AppType::OpenClaw, provider_id, rest, request).await
}

pub async fn handle_hermes_passthrough(
    State(state): State<ProxyState>,
    Path((provider_id, rest)): Path<(String, String)>,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    handle_additive(state, AppType::Hermes, provider_id, rest, request).await
}

/// `/x/<app-id>/<provider-id>/<rest>` (declarative apps, CA-18).
pub async fn handle_declarative_passthrough(
    State(state): State<ProxyState>,
    Path((app_id, provider_id, rest)): Path<(String, String, String)>,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    let (spec, provider) =
        crate::services::declarative_apps::passthrough_provider(&state.db, &app_id, &provider_id)
            .map_err(|e| ProxyError::ConfigError(e.to_string()))?;
    let upstream = passthrough::declarative_upstream(&spec, &provider.values)
        .ok_or_else(|| ProxyError::ConfigError(format!("{app_id}: provider has no base URL")))?;
    let original = Provider::with_id(
        provider.id.clone(),
        provider.name.clone(),
        serde_json::json!({}),
        None,
    );
    let app = passthrough::intern(&spec.id);
    forward(state, app, vec![(original, upstream)], rest, request).await
}

/// The addressed provider and its same-protocol fallbacks (RT-02).
fn additive_chain(
    state: &ProxyState,
    app: &AppType,
    provider_id: &str,
) -> Result<Vec<(Provider, Upstream)>, ProxyError> {
    let load = |id: &str| -> Option<(Provider, Upstream)> {
        let provider = state
            .db
            .get_provider_by_id(id, app.as_str())
            .ok()
            .flatten()?;
        let upstream = passthrough::additive_upstream(app, &provider.settings_config)?;
        Some((provider, upstream))
    };
    let primary = load(provider_id).ok_or_else(|| {
        ProxyError::ConfigError(format!(
            "{}: unknown provider '{provider_id}' or no base URL",
            app.as_str()
        ))
    })?;
    let protocol = primary.1.protocol;
    let settings = PassthroughSettings::load(&state.db, app.as_str());
    let mut chain = vec![primary];
    for id in settings.fallbacks_of(provider_id) {
        if chain.iter().any(|(p, _)| &p.id == id) {
            continue;
        }
        match load(id) {
            Some(entry) if entry.1.protocol == protocol => chain.push(entry),
            _ => log::warn!(
                "[{}] fallback '{id}' of '{provider_id}' skipped (missing or another protocol)",
                app.as_str()
            ),
        }
    }
    Ok(chain)
}

async fn handle_additive(
    state: ProxyState,
    app: AppType,
    provider_id: String,
    rest: String,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    let chain = additive_chain(&state, &app, &provider_id)?;
    let app_str = passthrough::intern(app.as_str());
    forward(state, app_str, chain, rest, request).await
}

/// The key the client sent, used when the provider stores none (e.g. an
/// OpenCode provider whose key comes from the environment).
fn client_key(headers: &http::HeaderMap) -> Option<String> {
    let value = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    value("x-api-key")
        .or_else(|| value("x-goog-api-key"))
        .or_else(|| value("authorization").map(|v| v.strip_prefix("Bearer ").unwrap_or(v).trim()))
        .filter(|v| *v != "PROXY_MANAGED")
        .map(str::to_string)
}

async fn forward(
    state: ProxyState,
    app: &'static str,
    chain: Vec<(Provider, Upstream)>,
    rest: String,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    let (parts, req_body) = request.into_parts();
    let method = parts.method.clone();
    let uri = parts.uri;
    let headers = parts.headers;
    let extensions = parts.extensions;
    let protocol = chain[0].1.protocol;
    let mut body: Value = crate::proxy::inbound_json::read_json_body(req_body)
        .await?
        .unwrap_or(Value::Null);
    // RT-08: opt-in secret scanning, with the app's own setting.
    if let Some(blocked) =
        crate::proxy::secret_scan::apply_to_request(&state.db, app, &extensions, &mut body)
    {
        return Ok(blocked);
    }

    let rest = format!("/{}", rest.trim_start_matches('/'));
    let client_key = client_key(&headers);
    let providers: Vec<Provider> = chain
        .iter()
        .enumerate()
        .map(|(i, (original, upstream))| {
            // Only the addressed provider may use the client's own key.
            let key =
                upstream
                    .api_key
                    .as_deref()
                    .or(if i == 0 { client_key.as_deref() } else { None });
            passthrough::synthetic_provider(original, upstream, &rest, key)
        })
        .collect();
    let max_attempts = providers.len();

    let mut ctx = RequestContext::for_passthrough(
        &state,
        &body,
        &headers,
        &extensions,
        app,
        providers,
        protocol.error_protocol(),
    )
    .await?;
    if protocol == Protocol::Gemini {
        ctx = ctx.with_model_from_uri(&uri);
    }
    let endpoint = match uri.query() {
        Some(q) => format!("{rest}?{q}"),
        None => rest.clone(),
    };
    let is_stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false)
        || rest.contains(":streamGenerateContent");

    let forwarder = ctx
        .create_forwarder(&state)
        .with_passthrough(app, max_attempts);
    let mut result = match forwarder
        .forward_with_retry(
            &protocol.forward_app(),
            method,
            &endpoint,
            &body,
            headers,
            extensions,
            ctx.get_providers(),
        )
        .await
    {
        Ok(result) => result,
        Err(mut err) => {
            if let Some(provider) = err.provider.take() {
                ctx.provider = provider;
            }
            log_forward_error(&state, &ctx, is_stream, &err.error);
            return Err(err.error);
        }
    };

    let connection_guard = result.connection_guard.take();
    ctx.outbound_model = result.outbound_model.take();
    ctx.provider = result.provider;
    process_response(
        result.response,
        &ctx,
        &state,
        protocol.parser(&rest),
        connection_guard,
    )
    .await
}
