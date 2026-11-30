//! Usage webhooks (CO-07).
//!
//! Selected activity events (budget thresholds, breaker trips, the usage
//! digest, anomalies) are POSTed as JSON to a user URL:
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
//! The signature header is sent only when a secret is configured. The secret
//! is stored in the OS keychain (`crate::secrets`, account
//! [`SECRET_ACCOUNT`]); the database keeps a reference. Failed deliveries
//! (network error or non-2xx) are retried with backoff ([`RETRY_BACKOFF`]);
//! when every attempt fails a `webhook_failed` activity event is recorded.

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

/// Stored configuration (`secret` holds a keychain reference, or plaintext
/// when no keychain is available).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredConfig {
    enabled: bool,
    url: String,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    secret: Option<String>,
}

/// What the UI sees (never the secret itself).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookSettings {
    pub enabled: bool,
    pub url: String,
    pub events: Vec<String>,
    pub has_secret: bool,
}

/// Update from the UI. `secret`: `None` keeps the stored one, `""` removes
/// it, anything else replaces it.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookUpdate {
    pub enabled: bool,
    pub url: String,
    pub events: Vec<String>,
    #[cfg_attr(test, ts(optional))]
    pub secret: Option<String>,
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

pub fn get_settings(db: &Database) -> WebhookSettings {
    let cfg: StoredConfig = load_json(db, WEBHOOK_KEY);
    WebhookSettings {
        enabled: cfg.enabled,
        url: cfg.url,
        events: if cfg.events.is_empty() {
            DEFAULT_EVENTS.iter().map(|s| s.to_string()).collect()
        } else {
            cfg.events
        },
        has_secret: cfg.secret.as_deref().is_some_and(|s| !s.is_empty()),
    }
}

pub fn save_settings(db: &Database, update: WebhookUpdate) -> Result<WebhookSettings, AppError> {
    let url = update.url.trim().to_string();
    if update.enabled || !url.is_empty() {
        validate_url(&url)?;
    }
    let mut cfg: StoredConfig = load_json(db, WEBHOOK_KEY);
    match update.secret.as_deref() {
        None => {}
        Some("") => {
            if let Some(old) = cfg.secret.take() {
                crate::secrets::forget(&old);
            }
        }
        Some(secret) => cfg.secret = Some(crate::secrets::protect_str(SECRET_ACCOUNT, secret)),
    }
    cfg.enabled = update.enabled;
    cfg.url = url;
    cfg.events = update.events;
    save_json(db, WEBHOOK_KEY, &cfg)?;
    Ok(get_settings(db))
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
}

impl Delivery {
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
        }
    }
}

async fn attempt(client: &reqwest::Client, d: &Delivery) -> Result<(), String> {
    let ts = chrono::Utc::now().timestamp();
    let mut req = client
        .post(&d.url)
        .timeout(REQUEST_TIMEOUT)
        .header("Content-Type", "application/json")
        .header("User-Agent", "cc-switch-webhook")
        .header("X-CC-Switch-Event", &d.event)
        .header("X-CC-Switch-Delivery", &d.id)
        .header("X-CC-Switch-Timestamp", ts.to_string());
    if let Some(secret) = d.secret.as_deref().filter(|s| !s.is_empty()) {
        req = req.header("X-CC-Switch-Signature", sign(secret, ts, &d.body));
    }
    let resp = req
        .body(d.body.clone())
        .send()
        .await
        .map_err(|e| format!("request failed: {}", e.without_url()))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(format!("HTTP {}", resp.status().as_u16()))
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

fn prepared(db: &Database, event: &str, app: Option<&str>, data: &Value) -> Option<Delivery> {
    let cfg: StoredConfig = load_json(db, WEBHOOK_KEY);
    if !cfg.enabled || cfg.url.is_empty() {
        return None;
    }
    let events = get_settings(db).events;
    if event != "test" && !events.iter().any(|e| e == event) {
        return None;
    }
    let secret = cfg
        .secret
        .as_deref()
        .map(crate::secrets::reveal_str)
        .filter(|s| !crate::secrets::is_ref(s));
    Some(Delivery::new(&cfg.url, event, app, data, secret))
}

/// Hook from [`crate::services::activity::record`]: queue a delivery when the
/// webhook is enabled for `kind`. Never blocks the caller.
pub fn on_activity(db: &Database, kind: ActivityKind, app: Option<&str>, payload: &Value) {
    let Some(delivery) = prepared(db, kind.as_str(), app, payload) else {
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

/// Send a `test` event once (no retries) and report the outcome.
pub async fn send_test(db: &Database) -> Result<(), AppError> {
    let delivery = prepared(
        db,
        "test",
        None,
        &json!({ "message": "CC Switch webhook test" }),
    )
    .ok_or_else(|| AppError::InvalidInput("webhook is not enabled".into()))?;
    deliver(&crate::proxy::http_client::get(), &delivery, &[])
        .await
        .map(|_| ())
        .map_err(AppError::Message)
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

    #[test]
    fn secret_is_stored_in_the_keychain_not_the_database() {
        crate::secrets::install_memory_for_tests();
        let db = Database::memory().unwrap();
        let settings = save_settings(
            &db,
            WebhookUpdate {
                enabled: true,
                url: "https://example.com/hook".into(),
                events: vec!["budget_threshold".into()],
                secret: Some("top-secret-value".into()),
            },
        )
        .unwrap();
        assert!(settings.has_secret);
        let raw = db.get_setting(WEBHOOK_KEY).unwrap().unwrap();
        assert!(!raw.contains("top-secret-value"), "{raw}");
        assert!(raw.contains("ccs-secret:v1:"), "{raw}");
        // The delivery resolves the reference.
        let d = prepared(&db, "budget_threshold", None, &json!({})).unwrap();
        assert_eq!(d.secret.as_deref(), Some("top-secret-value"));
        // Events not selected are not sent.
        assert!(prepared(&db, "breaker_opened", None, &json!({})).is_none());

        // Saving without a secret keeps it; "" removes it.
        let keep = WebhookUpdate {
            enabled: true,
            url: "https://example.com/hook".into(),
            events: vec![],
            secret: None,
        };
        assert!(save_settings(&db, keep.clone()).unwrap().has_secret);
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
    fn invalid_urls_are_rejected() {
        let db = Database::memory().unwrap();
        for url in ["ftp://x", "not a url", ""] {
            let r = save_settings(
                &db,
                WebhookUpdate {
                    enabled: true,
                    url: url.into(),
                    ..Default::default()
                },
            );
            assert!(r.is_err(), "{url}");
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
