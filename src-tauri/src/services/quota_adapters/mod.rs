//! Coding-plan quota queries as declarative adapters (FEAT-15).
//!
//! Kimi For Coding, Zhipu GLM (CN / EN / team plan), MiniMax (CN / EN), ZenMux
//! and Volcengine Ark Agent / Coding Plan are data in `coding_plan.json`, run
//! by one engine: [`schema`] (strict, validated adapter format), [`eval`]
//! (pure response → tiers evaluation) and the request runner below. Adapters
//! can be overridden or added through the signed preset feed
//! (`codingPlanAdapters`, FEAT-05); the bundled file is the fallback.
//!
//! Error channels (unchanged from the hand-written code this replaces, and
//! shared with the balance and subscription services):
//! - `Err(String)` = transient transport failure (network, timeout, body read
//!   cut off). The frontend rejects, retries and keeps the last good value.
//! - `Ok(success: false)` = deterministic failure (missing credentials,
//!   unknown provider, authentication, non-2xx, invalid JSON, business error),
//!   shown right away.

mod eval;
mod schema;
mod sign;

use self::schema::{AuthScheme, Credential, Flow, Method, QuotaAdapter, RequestSpec, BASE_URL};
use super::subscription::{CredentialStatus, QuotaTier, SubscriptionQuota};
use serde_json::Value;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) use self::schema::QuotaAdapter as CodingPlanAdapter;

const TOOL: &str = "coding_plan";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Raw response kept in the "no quota found" error, for diagnosing field names.
const RAW_SUMMARY_CHARS: usize = 700;

// ── registry ────────────────────────────────────────────────

fn bundled() -> &'static [QuotaAdapter] {
    static ADAPTERS: OnceLock<Vec<QuotaAdapter>> = OnceLock::new();
    ADAPTERS.get_or_init(|| {
        let adapters: Vec<QuotaAdapter> = serde_json::from_str(include_str!("coding_plan.json"))
            .expect("coding_plan.json is valid (checked by tests)");
        debug_assert!(adapters.iter().all(|a| a.validate().is_ok()));
        adapters
    })
}

/// Adapters from the verified preset feed: a trusted one with a bundled id
/// replaces that adapter, a new id is matched before the bundled ones.
static FEED_ADAPTERS: RwLock<Vec<QuotaAdapter>> = RwLock::new(Vec::new());

pub(crate) fn set_feed_adapters(feed: Vec<QuotaAdapter>) {
    *FEED_ADAPTERS.write().unwrap_or_else(|e| e.into_inner()) = feed;
}

/// Strictly parse and validate the feed's `codingPlanAdapters` section.
pub(crate) fn parse_feed_adapters(values: &[Value]) -> Result<Vec<QuotaAdapter>, String> {
    let mut seen = std::collections::HashSet::new();
    values
        .iter()
        .map(|v| {
            let a: QuotaAdapter = serde_json::from_value(v.clone())
                .map_err(|e| format!("invalid coding plan adapter: {e}"))?;
            a.validate()?;
            if !seen.insert(a.id.clone()) {
                return Err(format!("duplicate coding plan adapter '{}'", a.id));
            }
            Ok(a)
        })
        .collect()
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()?
        .host_str()
        .map(|h| h.to_ascii_lowercase())
}

/// A feed adapter sends the user's credentials, so every request must go to
/// the provider's own host (`{baseUrl}` or the base URL's host) or to a host
/// the bundled adapter with the same id already uses.
fn feed_adapter_trusted(adapter: &QuotaAdapter, base_url: &str) -> bool {
    let provider_host = host_of(base_url);
    let bundled_hosts: Vec<String> = bundled()
        .iter()
        .filter(|b| b.id == adapter.id)
        .flat_map(|b| &b.requests)
        .filter_map(|r| schema::literal_url_host(&r.url).ok())
        .collect();
    adapter.requests.iter().all(|r| {
        if r.url == BASE_URL {
            return true;
        }
        match schema::literal_url_host(&r.url) {
            Ok(host) => {
                provider_host.as_deref() == Some(host.as_str()) || bundled_hosts.contains(&host)
            }
            Err(_) => false,
        }
    })
}

fn detect(base_url: &str, provider: Option<&str>) -> Option<QuotaAdapter> {
    if !crate::services::preset_feed::feed_enabled() {
        return detect_with(&[], base_url, provider);
    }
    let feed = FEED_ADAPTERS.read().unwrap_or_else(|e| e.into_inner());
    detect_with(&feed, base_url, provider)
}

/// Explicit provider first (e.g. `zhipu_team`, whose base URL equals the
/// personal plan's), then the first adapter whose host pattern is in the base
/// URL. Trusted feed adapters come before the bundled ones they do not replace.
fn detect_with(
    feed: &[QuotaAdapter],
    base_url: &str,
    provider: Option<&str>,
) -> Option<QuotaAdapter> {
    let url = base_url.to_lowercase();
    let matches_host = |a: &QuotaAdapter| {
        a.hosts
            .iter()
            .any(|h| url.contains(h.to_lowercase().as_str()))
    };
    let matches_provider = |a: &QuotaAdapter| matches!((provider, &a.provider), (Some(p), Some(q)) if p.eq_ignore_ascii_case(q));
    let trusted: Vec<&QuotaAdapter> = feed
        .iter()
        .filter(|a| {
            let ok = feed_adapter_trusted(a, base_url);
            if !ok && (matches_host(a) || matches_provider(a)) {
                log::warn!(
                    "[CodingPlan] feed adapter '{}' targets a host the provider does not use; ignored",
                    a.id
                );
            }
            ok
        })
        .collect();
    let all: Vec<&QuotaAdapter> = trusted
        .iter()
        .copied()
        .chain(
            bundled()
                .iter()
                .filter(|b| !trusted.iter().any(|f| f.id == b.id)),
        )
        .collect();
    all.iter()
        .find(|a| matches_provider(a))
        .or_else(|| all.iter().find(|a| matches_host(a)))
        .map(|a| (*a).clone())
}

// ── results ─────────────────────────────────────────────────

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn quota(
    status: CredentialStatus,
    message: Option<String>,
    tiers: Option<Vec<QuotaTier>>,
    error: Option<String>,
) -> SubscriptionQuota {
    SubscriptionQuota {
        tool: TOOL.to_string(),
        credential_status: status,
        credential_message: message,
        success: tiers.is_some(),
        tiers: tiers.unwrap_or_default(),
        extra_usage: None,
        error,
        queried_at: Some(now_millis()),
    }
}

fn make_error(msg: String) -> SubscriptionQuota {
    quota(CredentialStatus::Valid, None, None, Some(msg))
}

fn auth_error(detail: String) -> SubscriptionQuota {
    quota(
        CredentialStatus::Expired,
        Some("Invalid API key".to_string()),
        None,
        Some(detail),
    )
}

/// Missing credentials / unknown provider: NotFound, nothing queried.
fn not_found(error: &str) -> SubscriptionQuota {
    SubscriptionQuota {
        queried_at: None,
        credential_status: CredentialStatus::NotFound,
        ..make_error(error.to_string())
    }
}

// ── requests ────────────────────────────────────────────────

struct Credentials<'a> {
    api_key: &'a str,
    access_key_id: &'a str,
    secret_access_key: &'a str,
    team_organization_id: &'a str,
    team_project_id: &'a str,
}

impl Credentials<'_> {
    fn get(&self, c: Credential) -> &str {
        match c {
            Credential::ApiKey => self.api_key,
            Credential::AccessKeyId => self.access_key_id,
            Credential::SecretAccessKey => self.secret_access_key,
            Credential::TeamOrganizationId => self.team_organization_id,
            Credential::TeamProjectId => self.team_project_id,
        }
    }
}

/// Host label of the base URL with one of `prefixes` (case-sensitive, as
/// written by the user), else `default`.
fn host_label(base_url: &str, prefixes: &[String], default: &str) -> String {
    let host = base_url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(base_url)
        .split('/')
        .next()
        .unwrap_or("");
    host.split('.')
        .find(|p| prefixes.iter().any(|x| p.starts_with(x.as_str())))
        .map(str::to_string)
        .unwrap_or_else(|| default.to_string())
}

/// Request URL hook: golden tests redirect requests to a fixture server.
fn endpoint(url: &str) -> String {
    #[cfg(test)]
    {
        crate::services::coding_plan_golden::rewrite(url)
    }
    #[cfg(not(test))]
    {
        url.to_string()
    }
}

enum Outcome {
    /// 2xx JSON without an envelope error.
    Body(Value),
    /// Bad credentials: stop.
    Auth(String),
    /// Deterministic failure of this request.
    Soft(String),
    /// Transport failure: propagate as `Err`.
    Transient(String),
}

async fn send(
    req: &RequestSpec,
    base_url: &str,
    creds: &Credentials<'_>,
    vars: &[(&str, &str)],
) -> Outcome {
    let url = if req.url == BASE_URL {
        base_url.to_string()
    } else {
        req.url.clone()
    };
    let query = sign::canonical_query(
        req.query
            .iter()
            .map(|(k, v)| (k.as_str(), eval::fill(v, vars))),
    );
    let full = if query.is_empty() {
        url.clone()
    } else {
        format!("{url}?{query}")
    };

    let client = crate::proxy::http_client::get();
    let target = endpoint(&full);
    let mut builder = match req.method {
        Method::Get => client.get(&target),
        Method::Post => client.post(&target),
    };
    for (name, value) in &req.headers {
        builder = builder.header(name.as_str(), eval::fill(value, vars));
    }
    if let Some(AuthScheme::VolcengineV4 { service, region }) = &req.auth {
        let parsed = url::Url::parse(&url).ok();
        let host = parsed
            .as_ref()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        let path = parsed
            .as_ref()
            .map(|u| u.path().to_string())
            .unwrap_or_default();
        let region = eval::fill(region, vars);
        let method = match req.method {
            Method::Get => "GET",
            Method::Post => "POST",
        };
        let (authorization, x_date, x_content_sha256) = sign::volcengine_sign(
            &sign::VolcengineRequest {
                access_key_id: creds.access_key_id,
                secret_access_key: creds.secret_access_key,
                region: &region,
                service,
                method,
                host: &host,
                path: &path,
                canonical_query: &query,
                body: b"",
            },
            chrono::Utc::now(),
        );
        builder = builder
            .header("X-Date", x_date)
            .header("X-Content-Sha256", x_content_sha256)
            .header("Content-Type", sign::VOLCENGINE_CONTENT_TYPE)
            .header("Authorization", authorization)
            .body(Vec::new());
    }

    let resp = match builder.timeout(REQUEST_TIMEOUT).send().await {
        Ok(r) => r,
        Err(e) => return Outcome::Transient(format!("Network error: {e}")),
    };
    let hint = req
        .auth_hint
        .as_ref()
        .map(|h| format!(". {h}"))
        .unwrap_or_default();

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Outcome::Auth(format!("Authentication failed (HTTP {status}){hint}"));
    }
    if !status.is_success() {
        let raw = resp.text().await.unwrap_or_default();
        if let Some(env) = &req.error_envelope {
            // Some gateways report bad signatures as HTTP 400 with the same
            // error envelope as a 200.
            if let Ok(body) = serde_json::from_str::<Value>(&raw) {
                if let Some((code, msg)) = eval::envelope_error(env, &body) {
                    if eval::is_auth_code(env, &code) {
                        return Outcome::Auth(format!(
                            "Authentication failed (HTTP {status}, {code}): {msg}{hint}"
                        ));
                    }
                    return Outcome::Soft(format!("API error (HTTP {status}, {code}): {msg}"));
                }
            }
        }
        return Outcome::Soft(format!("API error (HTTP {status}): {raw}"));
    }

    // bytes() before parsing: a cut-off body is transient, while a complete
    // body that is not JSON is deterministic (reqwest's json() mixes the two).
    let raw = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Outcome::Transient(format!("Failed to read response: {e}")),
    };
    let body: Value = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(e) => return Outcome::Soft(format!("Failed to parse response: {e}")),
    };
    if let Some(env) = &req.error_envelope {
        if let Some((code, msg)) = eval::envelope_error(env, &body) {
            if eval::is_auth_code(env, &code) {
                return Outcome::Auth(format!("Authentication failed ({code}): {msg}{hint}"));
            }
            return Outcome::Soft(format!("API error ({code}): {msg}"));
        }
    }
    Outcome::Body(body)
}

/// Run the adapter's requests in order (see [`Flow`]).
async fn run(
    adapter: &QuotaAdapter,
    base_url: &str,
    creds: &Credentials<'_>,
) -> Result<SubscriptionQuota, String> {
    let derived: Vec<(String, String)> = adapter
        .vars
        .iter()
        .map(|(name, v)| {
            (
                name.clone(),
                host_label(base_url, &v.host_label_prefix, &v.default),
            )
        })
        .collect();
    let mut vars: Vec<(&str, &str)> = vec![
        ("apiKey", creds.api_key),
        ("teamOrganizationId", creds.team_organization_id),
        ("teamProjectId", creds.team_project_id),
    ];
    vars.extend(derived.iter().map(|(k, v)| (k.as_str(), v.as_str())));

    let mut soft_errors: Vec<String> = Vec::new();
    let mut empty_responses: Vec<String> = Vec::new();
    for req in &adapter.requests {
        let prefix = |detail: String| match &req.label {
            Some(label) => format!("{label}: {detail}"),
            None => detail,
        };
        let failure = match send(req, base_url, creds, &vars).await {
            Outcome::Transient(detail) => return Err(prefix(detail)),
            Outcome::Auth(detail) => return Ok(auth_error(detail)),
            Outcome::Soft(detail) => detail,
            Outcome::Body(body) => match eval::parse_body(req, &body) {
                Err(detail) => detail,
                Ok((tiers, plan)) => {
                    if !tiers.is_empty() || req.on_empty == Flow::Stop {
                        return Ok(quota(CredentialStatus::Valid, plan, Some(tiers), None));
                    }
                    let raw: String = body.to_string().chars().take(RAW_SUMMARY_CHARS).collect();
                    let label = req.label.as_deref().unwrap_or(adapter.id.as_str());
                    empty_responses.push(format!("{label}={raw}"));
                    continue;
                }
            },
        };
        if req.on_error == Flow::Stop {
            return Ok(make_error(prefix(failure)));
        }
        soft_errors.push(prefix(failure));
    }

    let no_result = adapter
        .no_result_message
        .as_deref()
        .unwrap_or("No quota found in the response");
    Ok(make_error(if !soft_errors.is_empty() {
        soft_errors.join("; ")
    } else if !empty_responses.is_empty() {
        format!("{no_result}. Raw: {}", empty_responses.join(" || "))
    } else {
        no_result.to_string()
    }))
}

// ── public entry ────────────────────────────────────────────

/// Query a coding-plan quota. Transient transport failures return `Err`,
/// deterministic ones `Ok(success: false)` (see the module docs).
///
/// `coding_plan_provider` names vendors a base URL cannot tell apart (the
/// Zhipu team plan uses the personal plan's URL); otherwise the base URL picks
/// the adapter.
pub async fn get_coding_plan_quota(
    base_url: &str,
    api_key: &str,
    access_key_id: Option<&str>,
    secret_access_key: Option<&str>,
    coding_plan_provider: Option<&str>,
    team_organization_id: Option<&str>,
    team_project_id: Option<&str>,
) -> Result<SubscriptionQuota, String> {
    let Some(adapter) = detect(base_url, coding_plan_provider) else {
        return Ok(not_found("Unknown coding plan provider"));
    };
    let creds = Credentials {
        api_key,
        access_key_id: access_key_id.unwrap_or("").trim(),
        secret_access_key: secret_access_key.unwrap_or("").trim(),
        team_organization_id: team_organization_id.unwrap_or("").trim(),
        team_project_id: team_project_id.unwrap_or("").trim(),
    };
    if adapter
        .requires
        .iter()
        .any(|c| creds.get(*c).trim().is_empty())
    {
        return Ok(not_found(
            adapter
                .missing_credentials_message
                .as_deref()
                .unwrap_or("API key is empty"),
        ));
    }
    run(&adapter, base_url, &creds).await
}

#[cfg(test)]
mod tests;
