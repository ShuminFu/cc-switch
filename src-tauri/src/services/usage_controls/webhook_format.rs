//! Webhook payload formats (OB-10).
//!
//! `generic` is the signed CC Switch JSON document (CO-07). The chat formats
//! send a short message in the UI language, rendered from the activity
//! payload with the same templates as the OS notifications
//! ([`crate::services::activity_text`]):
//!
//! | format     | request                                                        |
//! |------------|----------------------------------------------------------------|
//! | `slack`    | `POST <incoming webhook URL>` `{"text": …}`                    |
//! | `discord`  | `POST <webhook URL>` `{"content": …, "username": "CC Switch"}` |
//! | `telegram` | `POST https://api.telegram.org/bot<token>/sendMessage`         |
//! |            | `{"chat_id": …, "text": …}`                                    |
//! | `ntfy`     | `POST <topic URL>`, plain-text body, `Title` / `Tags` headers, |
//! |            | optional `Authorization: Bearer <access token>`                |

use crate::services::activity::ActivityKind;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const TELEGRAM_API: &str = "https://api.telegram.org";
const TITLE: &str = "CC Switch";
/// Discord rejects `content` over 2000 characters, Telegram over 4096.
const DISCORD_MAX_CHARS: usize = 1900;
const TELEGRAM_MAX_CHARS: usize = 4000;
const SLACK_MAX_CHARS: usize = 3000;
const NTFY_MAX_CHARS: usize = 3500;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebhookFormat {
    #[default]
    Generic,
    Slack,
    Discord,
    Telegram,
    Ntfy,
}

/// What a format puts on the wire (besides the URL).
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub content_type: &'static str,
    pub body: String,
    pub headers: Vec<(&'static str, String)>,
}

/// The localized one-line message for an event (`kind` is `None` for the
/// test event).
pub fn message(
    lang: &str,
    kind: Option<ActivityKind>,
    app: Option<&str>,
    data: &serde_json::Value,
) -> String {
    match kind {
        Some(kind) => crate::services::activity_text::notification_body(lang, kind, app, data),
        None => crate::services::activity_text::webhook_test_message(lang).to_string(),
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Slack `mrkdwn` control characters.
fn slack_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// ntfy tag (an emoji short code) for an event.
fn ntfy_tag(event: &str) -> &'static str {
    match event {
        "budget_threshold" | "limit_reached" => "moneybag",
        "breaker_opened" | "failover_switched" | "hook_failed" | "apply_rolled_back" => "warning",
        "usage_digest" => "bar_chart",
        "usage_anomaly" => "chart_with_upwards_trend",
        "secret_detected" => "lock",
        "test" => "white_check_mark",
        _ => "bell",
    }
}

/// Render a chat-format request. `generic_body` is used for
/// [`WebhookFormat::Generic`]; `chat_id` for Telegram.
pub fn render(
    format: WebhookFormat,
    event: &str,
    message: &str,
    generic_body: &str,
    chat_id: Option<&str>,
) -> Rendered {
    let json_body = |value: serde_json::Value| Rendered {
        content_type: "application/json",
        body: value.to_string(),
        headers: Vec::new(),
    };
    match format {
        WebhookFormat::Generic => Rendered {
            content_type: "application/json",
            body: generic_body.to_string(),
            headers: Vec::new(),
        },
        WebhookFormat::Slack => json_body(json!({
            "text": format!("*{TITLE}* · {}", slack_escape(&truncate(message, SLACK_MAX_CHARS))),
        })),
        WebhookFormat::Discord => json_body(json!({
            "username": TITLE,
            "content": truncate(message, DISCORD_MAX_CHARS),
            // Never ping @everyone / roles from an event text.
            "allowed_mentions": { "parse": [] },
        })),
        WebhookFormat::Telegram => json_body(json!({
            "chat_id": chat_id.unwrap_or_default(),
            "text": format!("{TITLE} · {}", truncate(message, TELEGRAM_MAX_CHARS)),
            "disable_web_page_preview": true,
        })),
        WebhookFormat::Ntfy => Rendered {
            content_type: "text/plain; charset=utf-8",
            body: truncate(message, NTFY_MAX_CHARS),
            headers: vec![
                ("Title", TITLE.to_string()),
                ("Tags", ntfy_tag(event).to_string()),
            ],
        },
    }
}

/// The Telegram Bot API URL for `token`.
pub fn telegram_url(token: &str) -> String {
    format!("{TELEGRAM_API}/bot{token}/sendMessage")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn budget_payload() -> serde_json::Value {
        json!({"budgetName": "Team <ops>", "threshold": 80, "spentUsd": "8.00", "amountUsd": "10.00"})
    }

    fn golden(format: WebhookFormat, lang: &str) -> Rendered {
        let msg = message(
            lang,
            Some(ActivityKind::BudgetThreshold),
            Some("claude"),
            &budget_payload(),
        );
        render(
            format,
            "budget_threshold",
            &msg,
            "{\"generic\":true}",
            Some("-1001234"),
        )
    }

    #[test]
    fn golden_slack() {
        let r = golden(WebhookFormat::Slack, "en");
        assert_eq!(r.content_type, "application/json");
        assert_eq!(
            r.body,
            r#"{"text":"*CC Switch* · Budget \"Team &lt;ops&gt;\" reached 80% ($8.00 / $10.00)"}"#
        );
        assert!(r.headers.is_empty());
    }

    #[test]
    fn golden_discord() {
        let r = golden(WebhookFormat::Discord, "de");
        assert_eq!(
            r.body,
            r#"{"username":"CC Switch","content":"Budget „Team <ops>“ hat 80% erreicht ($8.00 / $10.00)","allowed_mentions":{"parse":[]}}"#
        );
    }

    #[test]
    fn golden_telegram() {
        let r = golden(WebhookFormat::Telegram, "zh");
        assert_eq!(
            r.body,
            r#"{"chat_id":"-1001234","text":"CC Switch · 预算「Team <ops>」已用 80%（$8.00 / $10.00）","disable_web_page_preview":true}"#
        );
        assert_eq!(
            telegram_url("123:abc"),
            "https://api.telegram.org/bot123:abc/sendMessage"
        );
    }

    #[test]
    fn golden_ntfy() {
        let r = golden(WebhookFormat::Ntfy, "fr");
        assert_eq!(r.content_type, "text/plain; charset=utf-8");
        assert_eq!(
            r.body,
            "Le budget « Team <ops> » a atteint 80 % (8.00 $ / 10.00 $)"
        );
        assert_eq!(
            r.headers,
            vec![
                ("Title", "CC Switch".to_string()),
                ("Tags", "moneybag".to_string())
            ]
        );
    }

    #[test]
    fn golden_generic_is_the_signed_document() {
        let r = golden(WebhookFormat::Generic, "en");
        assert_eq!(r.body, "{\"generic\":true}");
        assert_eq!(r.content_type, "application/json");
    }

    #[test]
    fn test_message_is_localized() {
        let en = message("en", None, None, &json!({}));
        let ja = message("ja", None, None, &json!({}));
        assert_eq!(en, "Test message from CC Switch: the webhook works.");
        assert_ne!(en, ja);
        let r = render(WebhookFormat::Ntfy, "test", &en, "", None);
        assert_eq!(r.headers[1].1, "white_check_mark");
    }

    #[test]
    fn long_messages_are_cut_to_the_service_limits() {
        let long = "x".repeat(10_000);
        let discord: serde_json::Value =
            serde_json::from_str(&render(WebhookFormat::Discord, "e", &long, "", None).body)
                .unwrap();
        assert_eq!(
            discord["content"].as_str().unwrap().chars().count(),
            DISCORD_MAX_CHARS
        );
        let telegram: serde_json::Value =
            serde_json::from_str(&render(WebhookFormat::Telegram, "e", &long, "", Some("1")).body)
                .unwrap();
        assert!(telegram["text"].as_str().unwrap().chars().count() <= 4096);
    }

    #[test]
    fn formats_serialize_lowercase() {
        assert_eq!(
            serde_json::to_string(&WebhookFormat::Ntfy).unwrap(),
            "\"ntfy\""
        );
        assert_eq!(
            serde_json::from_str::<WebhookFormat>("\"telegram\"").unwrap(),
            WebhookFormat::Telegram
        );
    }
}
