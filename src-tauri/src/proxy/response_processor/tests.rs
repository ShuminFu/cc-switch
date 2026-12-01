use super::*;
use crate::database::Database;
use crate::error::AppError;
use crate::provider::ProviderMeta;
use crate::proxy::failover_switch::FailoverSwitchManager;
use crate::proxy::provider_router::ProviderRouter;
use crate::proxy::providers::{
    codex_chat_history::CodexChatHistoryStore, gemini_shadow::GeminiShadowStore,
};
use crate::proxy::types::{ProxyConfig, ProxyStatus};
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::RwLock;

#[test]
fn test_strip_sse_field_accepts_optional_space() {
    assert_eq!(
        super::strip_sse_field("data: {\"ok\":true}", "data"),
        Some("{\"ok\":true}")
    );
    assert_eq!(
        super::strip_sse_field("data:{\"ok\":true}", "data"),
        Some("{\"ok\":true}")
    );
    assert_eq!(
        super::strip_sse_field("event: message_start", "event"),
        Some("message_start")
    );
    assert_eq!(
        super::strip_sse_field("event:message_start", "event"),
        Some("message_start")
    );
    assert_eq!(super::strip_sse_field("id:1", "data"), None);
}

#[test]
fn test_strip_hop_by_hop_response_headers_removes_standard_headers() {
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::CONNECTION,
        axum::http::HeaderValue::from_static("keep-alive"),
    );
    headers.insert(
        axum::http::header::HeaderName::from_static("keep-alive"),
        axum::http::HeaderValue::from_static("timeout=5"),
    );
    headers.insert(
        axum::http::header::TRANSFER_ENCODING,
        axum::http::HeaderValue::from_static("chunked"),
    );
    headers.insert(
        axum::http::header::HeaderName::from_static("proxy-connection"),
        axum::http::HeaderValue::from_static("keep-alive"),
    );
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/json"),
    );
    headers.insert(
        axum::http::header::CONTENT_LENGTH,
        axum::http::HeaderValue::from_static("12"),
    );

    strip_hop_by_hop_response_headers(&mut headers);

    assert!(!headers.contains_key(axum::http::header::CONNECTION));
    assert!(!headers.contains_key("keep-alive"));
    assert!(!headers.contains_key(axum::http::header::TRANSFER_ENCODING));
    assert!(!headers.contains_key("proxy-connection"));
    assert_eq!(
        headers.get(axum::http::header::CONTENT_TYPE),
        Some(&axum::http::HeaderValue::from_static("application/json"))
    );
    assert_eq!(
        headers.get(axum::http::header::CONTENT_LENGTH),
        Some(&axum::http::HeaderValue::from_static("12"))
    );
}

#[test]
fn test_strip_hop_by_hop_response_headers_removes_connection_listed_extensions() {
    let mut headers = HeaderMap::new();
    headers.append(
        axum::http::header::CONNECTION,
        axum::http::HeaderValue::from_static("x-trace-hop, x-debug-hop"),
    );
    headers.append(
        axum::http::header::CONNECTION,
        axum::http::HeaderValue::from_static("upgrade"),
    );
    headers.insert(
        axum::http::header::HeaderName::from_static("x-trace-hop"),
        axum::http::HeaderValue::from_static("trace"),
    );
    headers.insert(
        axum::http::header::HeaderName::from_static("x-debug-hop"),
        axum::http::HeaderValue::from_static("debug"),
    );
    headers.insert(
        axum::http::header::UPGRADE,
        axum::http::HeaderValue::from_static("websocket"),
    );
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("text/event-stream"),
    );

    strip_hop_by_hop_response_headers(&mut headers);

    assert!(!headers.contains_key(axum::http::header::CONNECTION));
    assert!(!headers.contains_key("x-trace-hop"));
    assert!(!headers.contains_key("x-debug-hop"));
    assert!(!headers.contains_key(axum::http::header::UPGRADE));
    assert_eq!(
        headers.get(axum::http::header::CONTENT_TYPE),
        Some(&axum::http::HeaderValue::from_static("text/event-stream"))
    );
}

fn build_state(db: Arc<Database>) -> ProxyState {
    ProxyState {
        db: db.clone(),
        config: Arc::new(RwLock::new(ProxyConfig::default())),
        status: Arc::new(RwLock::new(ProxyStatus::default())),
        start_time: Arc::new(RwLock::new(None)),
        current_providers: Arc::new(RwLock::new(HashMap::new())),
        provider_router: Arc::new(ProviderRouter::new(db.clone())),
        gemini_shadow: Arc::new(GeminiShadowStore::default()),
        codex_chat_history: Arc::new(CodexChatHistoryStore::default()),
        app_handle: None,
        failover_manager: Arc::new(FailoverSwitchManager::new(db)),
        guard: Arc::new(crate::proxy::request_guard::GuardState::default()),
        lan_tls_port: Arc::new(std::sync::atomic::AtomicU16::new(0)),
    }
}

fn seed_pricing(db: &Database) -> Result<(), AppError> {
    let conn = crate::database::lock_conn!(db.conn);
    conn.execute(
        "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params!["resp-model", "Resp Model", "1.0", "0"],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    conn.execute(
        "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params!["req-model", "Req Model", "2.0", "0"],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

fn insert_provider(
    db: &Database,
    id: &str,
    app_type: &str,
    meta: ProviderMeta,
) -> Result<(), AppError> {
    let meta_json = serde_json::to_string(&meta).map_err(|e| AppError::Database(e.to_string()))?;
    let conn = crate::database::lock_conn!(db.conn);
    conn.execute(
        "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![id, app_type, "Test Provider", "{}", meta_json],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

#[tokio::test]
async fn test_log_usage_uses_provider_override_config() -> Result<(), AppError> {
    let db = Arc::new(Database::memory()?);
    let app_type = "claude";

    db.set_default_cost_multiplier(app_type, "1.5")?;
    db.set_pricing_model_source(app_type, "response")?;
    seed_pricing(&db)?;

    let meta = ProviderMeta {
        cost_multiplier: Some("2".to_string()),
        pricing_model_source: Some("request".to_string()),
        ..ProviderMeta::default()
    };
    insert_provider(&db, "provider-1", app_type, meta)?;

    let state = build_state(db.clone());
    let usage = TokenUsage {
        input_tokens: 1_000_000,
        output_tokens: 0,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
        model: None,
        message_id: None,
    };

    log_usage(
        &state,
        "provider-1",
        app_type,
        "resp-model",
        "req-model",
        "req-model",
        usage,
        10,
        None,
        false,
        200,
        None,
    )
    .await;

    let conn = crate::database::lock_conn!(db.conn);
    let (model, request_model, total_cost, cost_multiplier): (String, String, String, String) =
        conn.query_row(
            "SELECT model, request_model, printf('%.6f', total_cost_micros / 1000000.0), cost_multiplier
                 FROM proxy_request_logs WHERE provider_id = ?1",
            ["provider-1"],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

    assert_eq!(model, "resp-model");
    assert_eq!(request_model, "req-model");
    assert_eq!(
        Decimal::from_str(&cost_multiplier).unwrap(),
        Decimal::from_str("2").unwrap()
    );
    assert_eq!(
        Decimal::from_str(&total_cost).unwrap(),
        Decimal::from_str("4").unwrap()
    );
    Ok(())
}

#[tokio::test]
async fn test_request_pricing_mode_anchors_to_outbound_model() -> Result<(), AppError> {
    let db = Arc::new(Database::memory()?);
    let app_type = "claude";

    db.set_pricing_model_source(app_type, "request")?;
    seed_pricing(&db)?;
    {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('outbound-model', 'Outbound Model', '4.0', '0')",
            [],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    }

    insert_provider(&db, "provider-3", app_type, ProviderMeta::default())?;

    let state = build_state(db.clone());
    let usage = TokenUsage {
        input_tokens: 1_000_000,
        output_tokens: 0,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
        model: None,
        message_id: None,
    };

    // 路由接管场景：客户端请求 req-model（$2/M），代理实际发出 outbound-model
    // （$4/M），上游回显 resp-model。「按请求计价」必须锚定实际发出的模型。
    log_usage(
        &state,
        "provider-3",
        app_type,
        "resp-model",
        "req-model",
        "outbound-model",
        usage,
        10,
        None,
        false,
        200,
        None,
    )
    .await;

    let conn = crate::database::lock_conn!(db.conn);
    let (model, request_model, total_cost): (String, String, String) = conn
        .query_row(
            "SELECT model, request_model, printf('%.6f', total_cost_micros / 1000000.0)
                 FROM proxy_request_logs WHERE provider_id = ?1",
            ["provider-3"],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

    // model / request_model 列不受计价锚点影响
    assert_eq!(model, "resp-model");
    assert_eq!(request_model, "req-model");
    // 按 outbound-model（$4/M）计价，而不是 req-model（$2/M）或 resp-model（$1/M）
    assert_eq!(
        Decimal::from_str(&total_cost).unwrap(),
        Decimal::from_str("4").unwrap()
    );
    Ok(())
}

#[tokio::test]
async fn test_claude_desktop_inherits_claude_global_defaults() -> Result<(), AppError> {
    use crate::proxy::usage::logger::UsageLogger;

    let db = Arc::new(Database::memory()?);

    // 全局计费配置只有 claude/codex/gemini 三行；claude-desktop 的
    // 全局默认必须继承 claude，而不是静默落回工厂默认（1 / response）
    db.set_default_cost_multiplier("claude", "1.5")?;
    db.set_pricing_model_source("claude", "request")?;

    let logger = UsageLogger::new(&db);
    let (multiplier, source) = logger
        .resolve_pricing_config("nonexistent-provider", "claude-desktop")
        .await;

    assert_eq!(multiplier, Decimal::from_str("1.5").unwrap());
    assert_eq!(source, "request");
    Ok(())
}

#[tokio::test]
async fn test_log_usage_falls_back_to_global_defaults() -> Result<(), AppError> {
    let db = Arc::new(Database::memory()?);
    let app_type = "claude";

    db.set_default_cost_multiplier(app_type, "1.5")?;
    db.set_pricing_model_source(app_type, "response")?;
    seed_pricing(&db)?;

    let meta = ProviderMeta::default();
    insert_provider(&db, "provider-2", app_type, meta)?;

    let state = build_state(db.clone());
    let usage = TokenUsage {
        input_tokens: 1_000_000,
        output_tokens: 0,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
        model: None,
        message_id: None,
    };

    log_usage(
        &state,
        "provider-2",
        app_type,
        "resp-model",
        "req-model",
        "req-model",
        usage,
        10,
        None,
        false,
        200,
        None,
    )
    .await;

    let conn = crate::database::lock_conn!(db.conn);
    let (total_cost, cost_multiplier): (String, String) = conn
        .query_row(
            "SELECT printf('%.6f', total_cost_micros / 1000000.0), cost_multiplier
                 FROM proxy_request_logs WHERE provider_id = ?1",
            ["provider-2"],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

    assert_eq!(
        Decimal::from_str(&cost_multiplier).unwrap(),
        Decimal::from_str("1.5").unwrap()
    );
    assert_eq!(
        Decimal::from_str(&total_cost).unwrap(),
        Decimal::from_str("1.5").unwrap()
    );
    Ok(())
}
