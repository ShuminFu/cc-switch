//! DX-05: hot paths exposed to the criterion benches in `benches/` only
//! (`cargo bench --features bench`). Not part of the app's API.

pub use crate::proxy::handler_config::claude_stream_usage_event_filter;
pub use crate::proxy::handler_context::StreamingTimeoutConfig;
pub use crate::proxy::providers::streaming::{
    create_anthropic_sse_stream, create_anthropic_sse_stream_with_usage,
};
// NX-01: passthrough vs converted streaming overhead (benches/sse_overhead.rs).
pub use crate::proxy::response_processor::SseUsageCollector;
// CA-17: the Responses and Gemini converters, fed usage like the chat one.
pub use crate::proxy::providers::converter_usage::feed_converter_usage;
pub use crate::proxy::providers::streaming_responses::create_anthropic_sse_stream_from_responses;

/// The Gemini → Anthropic converter without shadow store or tool hints.
pub fn gemini_to_anthropic_sse_stream(
    stream: impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    crate::proxy::providers::streaming_gemini::create_anthropic_sse_stream_from_gemini(
        stream, None, None, None, None,
    )
}

/// RT-08: secret scan of a request body's prompt (benches/secret_scan.rs).
pub use crate::proxy::secret_scan::scan_body as secret_scan_body;

/// The proxy's logged SSE passthrough without a connection guard.
pub fn logged_passthrough_stream(
    stream: impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
    usage_collector: Option<SseUsageCollector>,
    timeout_config: StreamingTimeoutConfig,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    crate::proxy::response_processor::create_logged_passthrough_stream(
        stream,
        "bench",
        usage_collector,
        timeout_config,
        None,
    )
}
pub use crate::proxy::providers::transform::{
    anthropic_to_openai_with_reasoning_content, openai_to_anthropic,
};
pub use crate::proxy::providers::transform_codex_anthropic::anthropic_sse_to_message_value;
pub use crate::proxy::providers::transform_responses::{
    anthropic_to_responses, responses_to_anthropic,
};
pub use crate::session_manager::scan_sessions;
// UX-11 / UX-12 performance budgets (benches/sessions.rs).
pub use crate::database::Database;
pub use crate::session_manager::export::{render as render_export, ExportFormat, ExportHeader};
pub use crate::session_manager::search::{search as search_sessions, sync as sync_search_index};
pub use crate::session_manager::{SessionMessage, SessionMeta};

// OB-03 / OB-04 budgets (benches/usage_queries.rs).
pub use crate::services::statusline::{compute as statusline_compute, open_read_only, StatusInput};

/// Open an existing database file as-is (no migrations).
pub fn open_usage_database(path: &std::path::Path) -> Database {
    Database {
        conn: std::sync::Mutex::new(rusqlite::Connection::open(path).expect("open")),
        read_cache: Default::default(),
    }
}

/// QA-07: empty the latency day cache, so the next report fills it (cold).
pub fn clear_latency_day_cache(db: &Database) {
    db.conn
        .lock()
        .expect("conn")
        .execute("DELETE FROM latency_day_cache", [])
        .expect("clear latency cache");
}

/// QA-07: the backend part of start-up that the first paint waits for:
/// open (and if needed migrate) the database in the app's config dir, read
/// the settings and every app's providers and current provider. Returns the
/// number of providers read.
pub fn startup_first_paint() -> usize {
    let db = Database::init().expect("init database");
    let _ = crate::settings::get_settings();
    let mut providers = 0;
    for app in crate::app_config::AppType::all() {
        providers += db.get_all_providers(app.as_str()).expect("providers").len();
        let _ = crate::settings::get_effective_current_provider(&db, &app);
    }
    providers
}

/// Write a usage database with `rows` proxied requests over the last 30
/// days (8 providers, 6 models, 500 sessions, three budgets) to `path`.
pub fn seed_usage_database(path: &std::path::Path, rows: usize) {
    let db = Database::memory().expect("memory db");
    let conn = db.conn.lock().expect("conn");
    let now = chrono::Utc::now().timestamp();
    conn.execute_batch("BEGIN").expect("begin");
    {
        let mut stmt = conn
            .prepare(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, cache_read_tokens, total_cost_usd,
                    latency_ms, first_token_ms, status_code, created_at, session_id,
                    is_streaming)
                 VALUES (?1, ?2, 'claude', ?3, 1000, 200, 500, ?4, ?5, ?6, 200, ?7, ?8, 1)",
            )
            .expect("prepare");
        let mut seed: u64 = 7;
        for i in 0..rows {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let r = seed >> 33;
            stmt.execute(rusqlite::params![
                format!("r{i}"),
                format!("p{}", r % 8),
                format!("model-{}", (r >> 3) % 6),
                format!("{:.6}", (r % 1000) as f64 / 10_000.0),
                (200 + r % 8000) as i64,
                (50 + (r >> 7) % 1500) as i64,
                // Appended in time order, like the real log.
                now - 30 * 86400 + (i as i64 * 30 * 86400) / rows.max(1) as i64,
                format!("session-{}", (r >> 13) % 500),
            ])
            .expect("insert");
        }
    }
    let budgets = serde_json::json!([
        { "id": "g", "name": "Monthly", "scope": "global", "period": "monthly",
          "amountUsd": 500, "action": "notify" },
        { "id": "s", "name": "Session", "scope": "session", "period": "daily",
          "amountUsd": 5, "action": "block" },
        { "id": "r", "name": "5h", "scope": "app", "app": "claude", "period": "rolling",
          "rollingHours": 5, "amountUsd": 20, "action": "throttle" }
    ]);
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('usage_budgets', ?1)",
        [budgets.to_string()],
    )
    .expect("budgets");
    conn.execute_batch(
        "INSERT INTO providers (id, app_type, name, settings_config, is_current)
           VALUES ('p0', 'claude', 'Relay', '{}', 1);
         COMMIT;",
    )
    .expect("seed");
    let _ = std::fs::remove_file(path);
    conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])
        .expect("vacuum into");
}
