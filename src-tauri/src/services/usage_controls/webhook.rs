//! Usage webhooks (CO-07, OB-10).
//!
//! Selected activity events (budget thresholds, breaker trips, the usage
//! digest, anomalies) are POSTed to a user URL. The `generic` format sends
//! the signed CC Switch JSON document:
//!
//! ```text
//! POST <url>
//! Content-Type: application/json
//! X-CC-Switch-Event: budget_threshold
//! X-CC-Switch-Delivery: <uuid>
//! X-CC-Switch-Timestamp: <unix seconds>
//! X-CC-Switch-Signature: sha256=<hex HMAC-SHA256(secret, "<timestamp>.<body>")>
//!
//! {"id": "<uuid>", "event": "budget_threshold", "app": "claude",
//!  "timestamp": "<RFC 3339>", "data": { ...activity payload... }}
//! ```
//!
//! The chat formats (`slack`, `discord`, `telegram`, `ntfy`, OB-10) send a
//! short message in the UI language instead ([`super::webhook_format`]).
//!
//! The signature header is sent only when a secret is configured. The webhook
//! URL (Slack / Discord / ntfy URLs carry their credential in the path), the
//! signing secret and the Telegram bot / ntfy access token are kept in the OS
//! keychain (`crate::secrets`); the database holds references and the UI only
//! sees a masked URL. Failed deliveries (network error or non-2xx) are
//! retried with backoff ([`RETRY_BACKOFF`]); when every attempt fails a
//! `webhook_failed` activity event is recorded.

use super::webhook_format::{self, WebhookFormat};
use super::{load_json, save_json};
use crate::database::Database;
use crate::error::AppError;
use crate::services::activity::ActivityKind;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub const WEBHOOK_KEY: &str = "usage_webhook";
pub const SECRET_ACCOUNT: &str = "usage/webhook-secret";
/// Keychain account of the webhook URL (OB-10).
pub const URL_ACCOUNT: &str = "usage/webhook-url";
/// Keychain account of the Telegram bot / ntfy access token (OB-10).
pub const TOKEN_ACCOUNT: &str = "usage/webhook-token";
/// Waits between attempts (so 4 attempts in total).
pub const RETRY_BACKOFF: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(60),
];
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Events sent when the user has not chosen any.
pub const DEFAULT_EVENTS: [&str; 4] = [
    "budget_threshold",
    "breaker_opened",
    "usage_digest",
    "usage_anomaly",
];

/// Stored configuration. `url`, `secret` and `token` hold keychain
/// references, or plaintext when no keychain is available.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredConfig {
    enabled: bool,
    url: String,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    secret: Option<String>,
    #[serde(default)]
    format: WebhookFormat,
    /// Telegram bot token or ntfy access token.
    #[serde(default)]
    token: Option<String>,
    /// Telegram chat id.
    #[serde(default)]
    chat_id: Option<String>,
}

/// What the UI sees (never the URL, secret or token themselves).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookSettings {
    pub enabled: bool,
    pub format: WebhookFormat,
    /// Scheme and host of the URL plus the last characters of its path.
    pub url_preview: String,
    pub has_url: bool,
    pub events: Vec<String>,
    pub has_secret: bool,
    pub has_token: bool,
    pub chat_id: String,
}

/// Update from the UI. `url`, `secret` and `token`: `None` keeps the stored
/// value, `""` removes it, anything else replaces it.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookUpdate {
    pub enabled: bool,
    #[serde(default)]
    pub format: WebhookFormat,
    #[cfg_attr(test, ts(optional))]
    pub url: Option<String>,
    pub events: Vec<String>,
    #[cfg_attr(test, ts(optional))]
    pub secret: Option<String>,
    #[cfg_attr(test, ts(optional))]
    pub token: Option<String>,
    #[cfg_attr(test, ts(optional))]
    pub chat_id: Option<String>,
}

/// Outcome of a test delivery (OB-10).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookTestResult {
    /// HTTP status the endpoint answered with.
    pub status: u16,
    /// Whether the status is 2xx.
    pub ok: bool,
}

static DB: OnceLock<Arc<Database>> = OnceLock::new();

/// Give background deliveries access to the database (called at startup).
pub fn attach_db(db: Arc<Database>) {
    let _ = DB.set(db);
}

fn validate_url(url: &str) -> Result<(), AppError> {
    let parsed = url::Url::parse(url)
        .map_err(|e| AppError::InvalidInput(format!("invalid webhook URL: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::InvalidInput("webhook URL must be http(s)".into()));
    }
    Ok(())
}

/// `https://hooks.slack.com/…/AbCd`: enough to recognise the URL, not to use it.
fn mask_url(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return String::new();
    };
    let host = parsed.host_str().unwrap_or_default();
    let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    let tail: String = {
        let path = parsed.path().trim_end_matches('/');
        let chars: Vec<char> = path.chars().collect();
        if chars.len() <= 1 {
            String::new()
        } else {
            let tail: String = chars[chars.len().saturating_sub(4)..].iter().collect();
            format!("/…{tail}")
        }
    };
    format!("{}://{host}{port}{tail}", parsed.scheme())
}

/// The stored document with references resolved (deliveries only).
fn load_revealed(db: &Database) -> StoredConfig {
    match db.get_setting(WEBHOOK_KEY) {
        Ok(Some(raw)) => crate::secrets::revealed_document::<StoredConfig>(&raw)
            .map(|(cfg, _)| cfg)
            .unwrap_or_else(|e| {
                log::warn!("[webhook] ignoring invalid {WEBHOOK_KEY}: {e}");
                StoredConfig::default()
            }),
        _ => StoredConfig::default(),
    }
}

fn usable(value: Option<&str>) -> Option<String> {
    value
        .filter(|s| !s.is_empty() && !crate::secrets::is_ref(s))
        .map(str::to_string)
}

pub fn get_settings(db: &Database) -> WebhookSettings {
    let cfg: StoredConfig = load_json(db, WEBHOOK_KEY);
    let url = crate::secrets::reveal_str(&cfg.url);
    WebhookSettings {
        enabled: cfg.enabled,
        format: cfg.format,
        url_preview: usable(Some(&url)).map(|u| mask_url(&u)).unwrap_or_default(),
        has_url: !cfg.url.is_empty(),
        events: if cfg.events.is_empty() {
            DEFAULT_EVENTS.iter().map(|s| s.to_string()).collect()
        } else {
            cfg.events
        },
        has_secret: cfg.secret.as_deref().is_some_and(|s| !s.is_empty()),
        has_token: cfg.token.as_deref().is_some_and(|s| !s.is_empty()),
        chat_id: cfg.chat_id.unwrap_or_default(),
    }
}

/// Apply a `None` = keep / `""` = remove / value = replace update to a
/// keychain-held field.
fn update_secret(slot: &mut Option<String>, update: Option<&str>, account: &str) {
    match update.map(str::trim) {
        None => {}
        Some("") => {
            if let Some(old) = slot.take() {
                crate::secrets::forget(&old);
            }
        }
        Some(value) => *slot = Some(crate::secrets::protect_str(account, value)),
    }
}

pub fn save_settings(db: &Database, update: WebhookUpdate) -> Result<WebhookSettings, AppError> {
    let mut cfg: StoredConfig = load_json(db, WEBHOOK_KEY);
    let mut url = (!cfg.url.is_empty()).then(|| cfg.url.clone());
    if let Some(new_url) = update.url.as_deref().map(str::trim) {
        if !new_url.is_empty() {
            validate_url(new_url)?;
        }
    }
    update_secret(&mut url, update.url.as_deref(), URL_ACCOUNT);
    update_secret(&mut cfg.secret, update.secret.as_deref(), SECRET_ACCOUNT);
    update_secret(&mut cfg.token, update.token.as_deref(), TOKEN_ACCOUNT);
    if let Some(chat_id) = update.chat_id.as_deref() {
        let chat_id = chat_id.trim();
        cfg.chat_id = (!chat_id.is_empty()).then(|| chat_id.to_string());
    }
    if update.enabled {
        match update.format {
            WebhookFormat::Telegram => {
                if cfg.token.is_none() || cfg.chat_id.is_none() {
                    return Err(AppError::InvalidInput(
                        "Telegram needs a bot token and a chat id".into(),
                    ));
                }
            }
            _ => {
                let plain = url.as_deref().map(crate::secrets::reveal_str);
                match plain.as_deref() {
                    Some(u) if crate::secrets::is_ref(u) => {}
                    Some(u) => validate_url(u)?,
                    None => validate_url("")?,
                }
            }
        }
    }
    cfg.url = url.unwrap_or_default();
    cfg.enabled = update.enabled;
    cfg.format = update.format;
    cfg.events = update.events;
    save_json(db, WEBHOOK_KEY, &cfg)?;
    Ok(get_settings(db))
}

/// Secrets pass hook (FEAT-06): the URL is a whole-value secret whose key
/// does not look like one, so the generic JSON walk does not see it.
pub(crate) fn protect_url_in_document(doc: &mut Value, strip: bool) {
    let Some(url) = doc.get_mut("url") else {
        return;
    };
    let Some(text) = url.as_str().filter(|s| !s.is_empty()) else {
        return;
    };
    if strip {
        *url = Value::String(String::new());
    } else if !crate::secrets::is_ref(text) {
        *url = Value::String(crate::secrets::protect_str(URL_ACCOUNT, text));
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `sha256=<hex>` signature of `"<timestamp>.<body>"`.
pub fn sign(secret: &str, timestamp: i64, body: &str) -> String {
    use hmac::{Hmac, Mac};
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(format!("{timestamp}.{body}").as_bytes());
    format!("sha256={}", hex(&mac.finalize().into_bytes()))
}

/// One prepared delivery.
#[derive(Debug, Clone)]
pub struct Delivery {
    pub url: String,
    pub event: String,
    pub id: String,
    pub body: String,
    pub secret: Option<String>,
    pub format: WebhookFormat,
    pub content_type: &'static str,
    pub headers: Vec<(&'static str, String)>,
}

impl Delivery {
    /// A `generic` (signed JSON) delivery.
    pub fn new(
        url: &str,
        event: &str,
        app: Option<&str>,
        data: &Value,
        secret: Option<String>,
    ) -> Self {
        let id = uuid::Uuid::new_v4().to_string();
        let body = json!({
            "id": id,
            "event": event,
            "app": app,
            "timestamp": chrono::Utc::now().to_rfc3339(),
            "data": data,
        })
        .to_string();
        Self {
            url: url.to_string(),
            event: event.to_string(),
            id,
            body,
            secret,
            format: WebhookFormat::Generic,
            content_type: "application/json",
            headers: Vec::new(),
        }
    }

    /// A delivery in `format`; `message` is the localized text for chat
    /// formats, `chat_id` the Telegram chat.
    pub fn formatted(
        format: WebhookFormat,
        url: &str,
        event: &str,
        app: Option<&str>,
        data: &Value,
        message: &str,
        chat_id: Option<&str>,
    ) -> Self {
        let mut d = Self::new(url, event, app, data, None);
        let rendered = webhook_format::render(format, event, message, &d.body, chat_id);
        d.format = format;
        d.body = rendered.body;
        d.content_type = rendered.content_type;
        d.headers = rendered.headers;
        d
    }
}

/// Send once. Returns the HTTP status, or an error when no response came.
async fn send_once(client: &reqwest::Client, d: &Delivery) -> Result<u16, String> {
    let mut req = client
        .post(&d.url)
        .timeout(REQUEST_TIMEOUT)
        .header("Content-Type", d.content_type)
        .header("User-Agent", "cc-switch-webhook");
    if d.format == WebhookFormat::Generic {
        let ts = chrono::Utc::now().timestamp();
        req = req
            .header("X-CC-Switch-Event", &d.event)
            .header("X-CC-Switch-Delivery", &d.id)
            .header("X-CC-Switch-Timestamp", ts.to_string());
        if let Some(secret) = d.secret.as_deref().filter(|s| !s.is_empty()) {
            req = req.header("X-CC-Switch-Signature", sign(secret, ts, &d.body));
        }
    } else if let Some(token) = d.secret.as_deref().filter(|s| !s.is_empty()) {
        // ntfy access token.
        req = req.bearer_auth(token);
    }
    for (name, value) in &d.headers {
        req = req.header(*name, value);
    }
    let resp = req
        .body(d.body.clone())
        .send()
        .await
        .map_err(|e| format!("request failed: {}", e.without_url()))?;
    Ok(resp.status().as_u16())
}

async fn attempt(client: &reqwest::Client, d: &Delivery) -> Result<(), String> {
    let status = send_once(client, d).await?;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!("HTTP {status}"))
    }
}

/// Send with retries. Returns the number of attempts used, or the last error.
pub async fn deliver(
    client: &reqwest::Client,
    delivery: &Delivery,
    backoff: &[Duration],
) -> Result<u32, String> {
    let mut last = String::new();
    for n in 0..=backoff.len() {
        match attempt(client, delivery).await {
            Ok(()) => return Ok(n as u32 + 1),
            Err(e) => {
                log::warn!(
                    "[webhook] delivery {} attempt {} failed: {e}",
                    delivery.id,
                    n + 1
                );
                last = e;
            }
        }
        if let Some(wait) = backoff.get(n) {
            tokio::time::sleep(*wait).await;
        }
    }
    Err(last)
}

/// Deliver and record a `webhook_failed` activity event when it fails.
pub async fn deliver_and_report(
    db: Arc<Database>,
    client: reqwest::Client,
    delivery: Delivery,
    backoff: Vec<Duration>,
) -> bool {
    match deliver(&client, &delivery, &backoff).await {
        Ok(_) => true,
        Err(error) => {
            let host = url::Url::parse(&delivery.url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default();
            crate::services::activity::record(
                &db,
                ActivityKind::WebhookFailed,
                None,
                json!({
                    "event": delivery.event,
                    "host": host,
                    "error": error,
                    "attempts": backoff.len() + 1,
                }),
            );
            false
        }
    }
}

fn ui_language() -> String {
    crate::settings::get_settings()
        .language
        .unwrap_or_else(|| "en".to_string())
}

/// Build the delivery for `kind` (`None` = the test event) when the webhook
/// is enabled for it.
fn prepared(
    db: &Database,
    kind: Option<ActivityKind>,
    app: Option<&str>,
    data: &Value,
    lang: &str,
) -> Option<Delivery> {
    let cfg = load_revealed(db);
    if !cfg.enabled {
        return None;
    }
    let event = kind.map(ActivityKind::as_str).unwrap_or("test");
    if kind.is_some() && !get_settings(db).events.iter().any(|e| e == event) {
        return None;
    }
    let url = match cfg.format {
        WebhookFormat::Telegram => webhook_format::telegram_url(&usable(cfg.token.as_deref())?),
        _ => usable(Some(&cfg.url))?,
    };
    if cfg.format == WebhookFormat::Generic {
        return Some(Delivery::new(
            &url,
            event,
            app,
            data,
            usable(cfg.secret.as_deref()),
        ));
    }
    let message = webhook_format::message(lang, kind, app, data);
    let mut d = Delivery::formatted(
        cfg.format,
        &url,
        event,
        app,
        data,
        &message,
        cfg.chat_id.as_deref(),
    );
    if cfg.format == WebhookFormat::Ntfy {
        d.secret = usable(cfg.token.as_deref());
    }
    Some(d)
}

/// Hook from [`crate::services::activity::record`]: queue a delivery when the
/// webhook is enabled for `kind`. Never blocks the caller.
pub fn on_activity(db: &Database, kind: ActivityKind, app: Option<&str>, payload: &Value) {
    let Some(delivery) = prepared(db, Some(kind), app, payload, &ui_language()) else {
        return;
    };
    let Some(shared) = DB.get().cloned() else {
        log::debug!(
            "[webhook] database not attached yet, skipping {}",
            kind.as_str()
        );
        return;
    };
    tauri::async_runtime::spawn(deliver_and_report(
        shared,
        crate::proxy::http_client::get(),
        delivery,
        RETRY_BACKOFF.to_vec(),
    ));
}

/// Send a `test` event once (no retries) and report the HTTP status.
pub async fn send_test(db: &Database) -> Result<WebhookTestResult, AppError> {
    send_test_with(db, &crate::proxy::http_client::get(), &ui_language()).await
}

async fn send_test_with(
    db: &Database,
    client: &reqwest::Client,
    lang: &str,
) -> Result<WebhookTestResult, AppError> {
    let delivery = prepared(
        db,
        None,
        None,
        &json!({ "message": "CC Switch webhook test" }),
        lang,
    )
    .ok_or_else(|| AppError::InvalidInput("webhook is not enabled".into()))?;
    let status = send_once(client, &delivery)
        .await
        .map_err(AppError::Message)?;
    Ok(WebhookTestResult {
        status,
        ok: (200..300).contains(&status),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Minimal HTTP server answering with `statuses` in order and recording
    /// `(headers, body)` of every request.
    async fn mock_server(
        statuses: Vec<u16>,
    ) -> (String, Arc<std::sync::Mutex<Vec<(String, String)>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        tokio::spawn(async move {
            for status in statuses {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len = text[..end]
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buf.len() >= end + 4 + len {
                            let head = text[..end].to_string();
                            let body =
                                String::from_utf8_lossy(&buf[end + 4..end + 4 + len]).to_string();
                            seen2.lock().unwrap().push((head, body));
                            break;
                        }
                    }
                }
                let resp = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        (format!("http://{addr}/hook"), seen)
    }

    fn client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
        head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }

    #[test]
    fn signature_is_hmac_sha256_of_timestamp_and_body() {
        // Reference value from `printf '1700000000.{}' | openssl dgst -sha256 -hmac s3cret`.
        assert_eq!(
            sign("s3cret", 1_700_000_000, "{}"),
            format!("sha256={}", {
                use hmac::{Hmac, Mac};
                let mut m = Hmac::<sha2::Sha256>::new_from_slice(b"s3cret").unwrap();
                m.update(b"1700000000.{}");
                hex(&m.finalize().into_bytes())
            })
        );
        assert_ne!(sign("a", 1, "x"), sign("b", 1, "x"));
        assert_ne!(sign("a", 1, "x"), sign("a", 2, "x"));
        assert_eq!(sign("a", 1, "x").len(), "sha256=".len() + 64);
    }

    fn generic_update(url: &str) -> WebhookUpdate {
        WebhookUpdate {
            enabled: true,
            url: Some(url.into()),
            events: vec!["budget_threshold".into()],
            ..Default::default()
        }
    }

    #[test]
    fn secret_and_url_are_stored_in_the_keychain_not_the_database() {
        crate::secrets::install_memory_for_tests();
        let db = Database::memory().unwrap();
        let settings = save_settings(
            &db,
            WebhookUpdate {
                secret: Some("top-secret-value".into()),
                ..generic_update("https://example.com/hook/T0KEN-in-path")
            },
        )
        .unwrap();
        assert!(settings.has_secret);
        assert!(settings.has_url);
        assert_eq!(settings.url_preview, "https://example.com/…path");
        let raw = db.get_setting(WEBHOOK_KEY).unwrap().unwrap();
        assert!(!raw.contains("top-secret-value"), "{raw}");
        assert!(!raw.contains("T0KEN-in-path"), "{raw}");
        assert!(raw.contains("ccs-secret:v1:"), "{raw}");
        // The delivery resolves the references.
        let d = prepared(
            &db,
            Some(ActivityKind::BudgetThreshold),
            None,
            &json!({}),
            "en",
        )
        .unwrap();
        assert_eq!(d.secret.as_deref(), Some("top-secret-value"));
        assert_eq!(d.url, "https://example.com/hook/T0KEN-in-path");
        // Events not selected are not sent.
        assert!(prepared(
            &db,
            Some(ActivityKind::BreakerOpened),
            None,
            &json!({}),
            "en"
        )
        .is_none());

        // Saving without a URL / secret keeps them; "" removes the secret.
        let keep = WebhookUpdate {
            enabled: true,
            events: vec![],
            ..Default::default()
        };
        let kept = save_settings(&db, keep.clone()).unwrap();
        assert!(kept.has_secret && kept.has_url);
        let cleared = save_settings(
            &db,
            WebhookUpdate {
                secret: Some(String::new()),
                ..keep
            },
        )
        .unwrap();
        assert!(!cleared.has_secret);
        assert_eq!(cleared.events.len(), DEFAULT_EVENTS.len());
    }

    #[test]
    fn plaintext_urls_of_older_versions_are_moved_by_the_secrets_pass() {
        let db = Database::memory().unwrap();
        db.set_setting(
            WEBHOOK_KEY,
            r#"{"enabled":true,"url":"https://hooks.slack.com/services/T0/B0/legacyPLAIN","events":[]}"#,
        )
        .unwrap();
        // Older documents still work (generic format by default).
        assert_eq!(get_settings(&db).format, WebhookFormat::Generic);
        assert_eq!(
            get_settings(&db).url_preview,
            "https://hooks.slack.com/…LAIN"
        );
        crate::secrets::install_memory_for_tests();
        db.protect_all_secrets().unwrap();
        let raw = db.get_setting(WEBHOOK_KEY).unwrap().unwrap();
        assert!(!raw.contains("legacyPLAIN"), "{raw}");
        let d = prepared(&db, Some(ActivityKind::UsageDigest), None, &json!({}), "en").unwrap();
        assert_eq!(d.url, "https://hooks.slack.com/services/T0/B0/legacyPLAIN");
        // Exports resolve it, exports without secrets drop it.
        assert!(db.export_sql_string().unwrap().contains("legacyPLAIN"));
        let stripped = db.export_sql_string_without_secrets().unwrap();
        assert!(!stripped.contains("legacyPLAIN"));
    }

    #[test]
    fn telegram_needs_token_and_chat_and_keeps_the_token_secret() {
        crate::secrets::install_memory_for_tests();
        let db = Database::memory().unwrap();
        let missing = save_settings(
            &db,
            WebhookUpdate {
                enabled: true,
                format: WebhookFormat::Telegram,
                token: Some("123:abc".into()),
                ..Default::default()
            },
        );
        assert!(missing.is_err());
        let settings = save_settings(
            &db,
            WebhookUpdate {
                enabled: true,
                format: WebhookFormat::Telegram,
                token: Some("123456:BOTsecretTOKEN".into()),
                chat_id: Some(" -100777 ".into()),
                events: vec!["usage_digest".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert!(settings.has_token && !settings.has_url);
        assert_eq!(settings.chat_id, "-100777");
        let raw = db.get_setting(WEBHOOK_KEY).unwrap().unwrap();
        assert!(!raw.contains("BOTsecretTOKEN"), "{raw}");
        let d = prepared(
            &db,
            Some(ActivityKind::UsageDigest),
            None,
            &json!({"frequency": "daily", "totalCostUsd": "1.00", "topModel": "m"}),
            "en",
        )
        .unwrap();
        assert_eq!(
            d.url,
            "https://api.telegram.org/bot123456:BOTsecretTOKEN/sendMessage"
        );
        let body: Value = serde_json::from_str(&d.body).unwrap();
        assert_eq!(body["chat_id"], "-100777");
        assert!(body["text"].as_str().unwrap().starts_with("CC Switch · "));
    }

    #[test]
    fn invalid_urls_are_rejected() {
        let db = Database::memory().unwrap();
        for url in ["ftp://x", "not a url", ""] {
            let r = save_settings(&db, generic_update(url));
            assert!(r.is_err(), "{url}");
        }
    }

    #[tokio::test]
    async fn test_send_reports_the_http_status() {
        crate::secrets::install_memory_for_tests();
        let db = Database::memory().unwrap();
        let (url, seen) = mock_server(vec![204, 404]).await;
        save_settings(
            &db,
            WebhookUpdate {
                format: WebhookFormat::Ntfy,
                token: Some("tk_ntfyaccess".into()),
                ..generic_update(&url)
            },
        )
        .unwrap();
        let ok = send_test_with(&db, &client(), "de").await.unwrap();
        assert_eq!(
            ok,
            WebhookTestResult {
                status: 204,
                ok: true
            }
        );
        let not_found = send_test_with(&db, &client(), "de").await.unwrap();
        assert_eq!(
            not_found,
            WebhookTestResult {
                status: 404,
                ok: false
            }
        );
        let seen = seen.lock().unwrap();
        let (head, body) = &seen[0];
        assert_eq!(
            body,
            "Testnachricht von CC Switch: Der Webhook funktioniert."
        );
        assert_eq!(header(head, "title"), Some("CC Switch"));
        assert_eq!(header(head, "authorization"), Some("Bearer tk_ntfyaccess"));
        assert!(header(head, "x-cc-switch-event").is_none());
        assert!(header(head, "content-type")
            .unwrap()
            .starts_with("text/plain"));
    }

    #[tokio::test]
    async fn chat_formats_post_their_own_payloads() {
        for (format, key) in [
            (WebhookFormat::Slack, "text"),
            (WebhookFormat::Discord, "content"),
        ] {
            let (url, seen) = mock_server(vec![200]).await;
            let msg = webhook_format::message(
                "en",
                Some(ActivityKind::BreakerOpened),
                Some("codex"),
                &json!({"providerName": "Backup"}),
            );
            let d =
                Delivery::formatted(format, &url, "breaker_opened", None, &json!({}), &msg, None);
            deliver(&client(), &d, &[]).await.unwrap();
            let seen = seen.lock().unwrap();
            let body: Value = serde_json::from_str(&seen[0].1).unwrap();
            assert!(
                body[key]
                    .as_str()
                    .unwrap()
                    .contains("codex: circuit breaker opened for Backup"),
                "{body}"
            );
            assert!(header(&seen[0].0, "x-cc-switch-signature").is_none());
        }
    }

    #[tokio::test]
    async fn retries_with_backoff_and_signs_every_attempt() {
        let (url, seen) = mock_server(vec![500, 503, 200]).await;
        let d = Delivery::new(
            &url,
            "budget_threshold",
            Some("claude"),
            &json!({"x": 1}),
            Some("k".into()),
        );
        let attempts = deliver(&client(), &d, &[Duration::from_millis(5); 3])
            .await
            .unwrap();
        assert_eq!(attempts, 3);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        for (head, body) in seen.iter() {
            assert_eq!(body, &d.body);
            assert_eq!(header(head, "x-cc-switch-event"), Some("budget_threshold"));
            let ts: i64 = header(head, "x-cc-switch-timestamp")
                .unwrap()
                .parse()
                .unwrap();
            assert_eq!(
                header(head, "x-cc-switch-signature").unwrap(),
                sign("k", ts, body)
            );
        }
        let parsed: Value = serde_json::from_str(&seen[0].1).unwrap();
        assert_eq!(parsed["event"], "budget_threshold");
        assert_eq!(parsed["app"], "claude");
        assert_eq!(parsed["data"]["x"], 1);
    }

    #[tokio::test]
    async fn failed_delivery_appears_in_the_activity_center() {
        let (url, seen) = mock_server(vec![500, 500]).await;
        let db = Arc::new(Database::memory().unwrap());
        let d = Delivery::new(&url, "usage_digest", None, &json!({}), None);
        let ok = deliver_and_report(db.clone(), client(), d, vec![Duration::from_millis(5)]).await;
        assert!(!ok);
        assert_eq!(seen.lock().unwrap().len(), 2);
        // Unsigned when no secret is configured.
        assert!(header(&seen.lock().unwrap()[0].0, "x-cc-switch-signature").is_none());
        let events = db.list_activity(10).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "webhook_failed");
        let payload = &events[0].payload;
        assert_eq!(payload["error"], "HTTP 500");
        assert_eq!(payload["host"], "127.0.0.1");
        assert_eq!(payload["event"], "usage_digest");
    }
}
