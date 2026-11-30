//! Tests for the usage statistics service.

use super::backfill::*;
use super::limits::*;
use super::pricing_resolve::*;
use super::*;
use crate::model_id::strip_model_date_suffix;
use crate::services::sql_helpers::INPUT_TOKEN_SEMANTICS_TOTAL;

fn local_ts(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> i64 {
    match Local.with_ymd_and_hms(year, month, day, hour, minute, second) {
        chrono::LocalResult::Single(dt) => dt.timestamp(),
        chrono::LocalResult::Ambiguous(earliest, _) => earliest.timestamp(),
        chrono::LocalResult::None => panic!("valid local datetime"),
    }
}

#[allow(clippy::too_many_arguments)]
fn insert_usage_log(
    conn: &Connection,
    request_id: &str,
    app_type: &str,
    provider_id: &str,
    model: &str,
    data_source: &str,
    created_at: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_creation_tokens: i64,
    status_code: i64,
    total_cost_usd: &str,
) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO proxy_request_logs (
            request_id, provider_id, app_type, model, request_model,
            input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
            input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
            total_cost_usd, latency_ms, status_code, created_at, data_source
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, '0', '0', '0', '0', ?, 100, ?, ?, ?)",
        params![
            request_id,
            provider_id,
            app_type,
            model,
            model,
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_creation_tokens,
            total_cost_usd,
            status_code,
            created_at,
            data_source
        ],
    )?;
    Ok(())
}

fn create_legacy_nullable_logs_table(conn: &Connection) -> Result<(), AppError> {
    conn.execute(
        "CREATE TABLE proxy_request_logs (
            request_id TEXT PRIMARY KEY,
            app_type TEXT NOT NULL,
            model TEXT NOT NULL,
            input_tokens INTEGER NOT NULL,
            output_tokens INTEGER NOT NULL,
            cache_read_tokens INTEGER NOT NULL,
            cache_creation_tokens INTEGER NOT NULL,
            status_code INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            data_source TEXT
        )",
        [],
    )?;
    Ok(())
}

#[test]
fn test_effective_filter_keeps_legacy_null_data_source_proxy_rows() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    create_legacy_nullable_logs_table(&conn)?;
    conn.execute(
        "INSERT INTO proxy_request_logs (
            request_id, app_type, model, input_tokens, output_tokens,
            cache_read_tokens, cache_creation_tokens, status_code, created_at, data_source
        ) VALUES ('legacy-proxy', 'codex', 'gpt-5.5', 10, 2, 1, 0, 200, 1000, NULL)",
        [],
    )?;

    let filter = effective_usage_log_filter("l");
    let sql = format!("SELECT COUNT(*) FROM proxy_request_logs l WHERE {filter}");
    let count: i64 = conn.query_row(&sql, [], |row| row.get(0))?;
    assert_eq!(count, 1);

    Ok(())
}

#[test]
fn test_matching_proxy_log_treats_legacy_null_data_source_as_proxy() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    create_legacy_nullable_logs_table(&conn)?;
    conn.execute(
        "INSERT INTO proxy_request_logs (
            request_id, app_type, model, input_tokens, output_tokens,
            cache_read_tokens, cache_creation_tokens, status_code, created_at, data_source
        ) VALUES ('legacy-proxy', 'codex', 'gpt-5.5', 10, 2, 1, 0, 200, 1000, NULL)",
        [],
    )?;

    let key = DedupKey {
        app_type: "codex",
        model: "gpt-5.5",
        input_tokens: 10,
        output_tokens: 2,
        cache_read_tokens: 1,
        cache_creation_tokens: 0,
        created_at: 1000,
    };
    assert!(has_matching_proxy_usage_log(&conn, &key)?);

    Ok(())
}

#[test]
fn test_claude_desktop_folds_into_claude_for_display() -> Result<(), AppError> {
    let db = Database::memory()?;
    let ts = local_ts(2026, 6, 10, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        // 一条 Claude Code 行 + 一条 Claude Desktop 网关行，同一时间窗。
        insert_usage_log(
            &conn,
            "cc-1",
            "claude",
            "p-claude",
            "claude-sonnet-4-5",
            "proxy",
            ts,
            100,
            10,
            0,
            0,
            200,
            "0.5",
        )?;
        insert_usage_log(
            &conn,
            "cd-1",
            "claude-desktop",
            "p-desktop",
            "claude-opus-4-8",
            "proxy",
            ts,
            200,
            20,
            0,
            0,
            200,
            "1.5",
        )?;
    }

    // ① 分应用汇总：desktop 折叠进 claude，不再单列 claude-desktop 桶。
    let by_app = db.get_usage_summary_by_app(None, None, None, None)?;
    assert_eq!(by_app.len(), 1, "应只剩一个合并后的 claude 桶");
    assert_eq!(by_app[0].app_type, "claude");
    assert_eq!(by_app[0].summary.total_requests, 2, "两条行都计入 claude");
    assert!(
        !by_app.iter().any(|a| a.app_type == "claude-desktop"),
        "不应再出现 claude-desktop 桶"
    );

    // ② 选中 claude 过滤：汇总应同时覆盖 desktop 行。
    let claude_summary = db.get_usage_summary(None, None, Some("claude"), None, None)?;
    assert_eq!(claude_summary.total_requests, 2);

    // ③ 请求日志按 claude 过滤返回两行，且 desktop 行投影仍是原始 app_type。
    let logs = db.get_request_logs(
        &LogFilters {
            app_type: Some("claude".to_string()),
            ..Default::default()
        },
        0, // 页码从 0 开始
        50,
    )?;
    assert_eq!(logs.total, 2, "claude 过滤含 desktop 行");
    assert!(
        logs.data.iter().any(|r| r.app_type == "claude-desktop"),
        "详情面板需要看到真实入口，行投影不可被折叠"
    );

    // ④ 折叠不外溢：codex 过滤为空。
    let codex_summary = db.get_usage_summary(None, None, Some("codex"), None, None)?;
    assert_eq!(codex_summary.total_requests, 0);

    Ok(())
}

#[test]
fn test_backfill_missing_usage_costs_uses_new_gpt_5_5_pricing() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "codex-gpt-5-5-zero-cost",
            "codex",
            "_codex_session",
            "gpt-5.5",
            "codex_session",
            1000,
            1_000_000,
            1_000_000,
            0,
            0,
            200,
            "0",
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 1);

    let conn = lock_conn!(db.conn);
    let (input_cost, output_cost, total_cost): (String, String, String) = conn.query_row(
        "SELECT input_cost_usd, output_cost_usd, total_cost_usd
         FROM proxy_request_logs WHERE request_id = 'codex-gpt-5-5-zero-cost'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(input_cost, "5.000000");
    assert_eq!(output_cost, "30.000000");
    assert_eq!(total_cost, "35.000000");

    Ok(())
}

#[test]
fn test_backfill_distinguishes_legacy_and_total_cache_semantics() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        // v12 mirror row: input = fresh + read; creation was reported separately.
        insert_usage_log(
            &conn,
            "legacy-cache-semantics",
            "codex",
            "p1",
            "gpt-5.5",
            "proxy",
            1000,
            800_000,
            0,
            600_000,
            200_000,
            200,
            "0",
        )?;
        // v13 proxy row: input = fresh + read + creation.
        insert_usage_log(
            &conn,
            "total-cache-semantics",
            "codex",
            "p1",
            "gpt-5.5",
            "proxy",
            1001,
            1_000_000,
            0,
            600_000,
            200_000,
            200,
            "0",
        )?;
        conn.execute(
            "UPDATE proxy_request_logs
             SET input_token_semantics = ?1
             WHERE request_id = 'total-cache-semantics'",
            [INPUT_TOKEN_SEMANTICS_TOTAL],
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 2);

    let conn = lock_conn!(db.conn);
    let mut stmt = conn.prepare(
        "SELECT request_id, input_cost_usd
         FROM proxy_request_logs
         WHERE request_id IN ('legacy-cache-semantics', 'total-cache-semantics')
         ORDER BY request_id",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        rows,
        vec![
            ("legacy-cache-semantics".to_string(), "1.000000".to_string()),
            ("total-cache-semantics".to_string(), "1.000000".to_string()),
        ]
    );

    Ok(())
}

#[test]
fn test_backfill_missing_usage_costs_uses_stored_multiplier() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "codex-gpt-5-5-multiplier",
            "codex",
            "_codex_session",
            "gpt-5.5",
            "codex_session",
            1000,
            1_000_000,
            0,
            0,
            0,
            200,
            "0",
        )?;
        conn.execute(
            "UPDATE proxy_request_logs
             SET cost_multiplier = '1.5'
             WHERE request_id = 'codex-gpt-5-5-multiplier'",
            [],
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 1);

    let conn = lock_conn!(db.conn);
    let (input_cost, total_cost): (String, String) = conn.query_row(
        "SELECT input_cost_usd, total_cost_usd
         FROM proxy_request_logs WHERE request_id = 'codex-gpt-5-5-multiplier'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(input_cost, "5.000000");
    assert_eq!(total_cost, "7.500000");

    Ok(())
}

#[test]
fn test_backfill_missing_usage_costs_falls_back_to_request_model() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                total_cost_usd, latency_ms, status_code, created_at, data_source
            ) VALUES (
                'codex-request-model-fallback', '_codex_session', 'codex', 'unknown', 'gpt-5.5',
                1000000, 0, 0, 0,
                '0', '0', '0', '0',
                '0', 100, 200, 1000, 'codex_session'
            )",
            [],
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 1);

    let conn = lock_conn!(db.conn);
    let total_cost: String = conn.query_row(
        "SELECT total_cost_usd
         FROM proxy_request_logs WHERE request_id = 'codex-request-model-fallback'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(total_cost, "5.000000");

    Ok(())
}

#[test]
fn test_backfill_skips_request_model_fallback_for_real_unpriced_model() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        // 路由接管场景：model 是上游回显的真实模型（缺定价），request_model
        // 是客户端别名（有定价）。回填不得按别名定价，必须保持 0 成本等待补价。
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                total_cost_usd, latency_ms, status_code, created_at, data_source
            ) VALUES (
                'takeover-unpriced-model', 'provider-1', 'claude',
                'takeover-real-model-unpriced', 'claude-sonnet-4-6',
                1000000, 0, 0, 0,
                '0', '0', '0', '0',
                '0', 100, 200, 1000, 'proxy'
            )",
            [],
        )?;
    }

    // request_model（claude-sonnet-4-6）有定价，但 model 是真实模型名：不得回退
    assert_eq!(db.backfill_missing_usage_costs()?, 0);

    {
        let conn = lock_conn!(db.conn);
        let total_cost: String = conn.query_row(
            "SELECT total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'takeover-unpriced-model'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(total_cost, "0");

        // 补上真实模型定价后，回填必须按真实模型价格修复（0 成本行未被污染固化）
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('takeover-real-model-unpriced', 'Takeover Real Model', '0.6', '2.5')",
            [],
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 1);

    let conn = lock_conn!(db.conn);
    let total_cost: String = conn.query_row(
        "SELECT total_cost_usd
         FROM proxy_request_logs WHERE request_id = 'takeover-unpriced-model'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(total_cost, "0.600000");

    Ok(())
}

#[test]
fn test_backfill_uses_persisted_pricing_model() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        // request 计价模式 + 接管：写入时锚定出站模型 kimi-k2-novel（当时缺价），
        // 但上游回显了别名 → model/request_model 都是 claude-sonnet-4-6（有定价）。
        // 回填必须按落库的 pricing_model 重算，不得换用 model 列的别名价格。
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model, pricing_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                total_cost_usd, latency_ms, status_code, created_at, data_source
            ) VALUES (
                'persisted-pricing-model', 'provider-1', 'claude',
                'claude-sonnet-4-6', 'claude-sonnet-4-6', 'kimi-k2-novel',
                1000000, 0, 0, 0,
                '0', '0', '0', '0',
                '0', 100, 200, 1000, 'proxy'
            )",
            [],
        )?;
    }

    // pricing_model（kimi-k2-novel）缺价：不得回退到 model 列的别名价格
    assert_eq!(db.backfill_missing_usage_costs()?, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('kimi-k2-novel', 'Kimi K2 Novel', '0.6', '2.5')",
            [],
        )?;
    }

    // 按 pricing_model 也能定位到该行（model/request_model 都不是 kimi-k2-novel）
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("kimi-k2-novel")?,
        1
    );

    let conn = lock_conn!(db.conn);
    let total_cost: String = conn.query_row(
        "SELECT total_cost_usd
         FROM proxy_request_logs WHERE request_id = 'persisted-pricing-model'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(total_cost, "0.600000");

    Ok(())
}

#[test]
fn test_scoped_backfill_matches_raw_alias_rows() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        // 代理日志按上游原文落库：带路由前缀和 :free 后缀的别名形式。
        // 精准回填的筛选必须归一化后匹配，否则这类行要等全量回填才更新。
        insert_usage_log(
            &conn,
            "openrouter-alias-zero-cost",
            "claude",
            "provider-1",
            "openrouter/moonshot/kimi-k2-novel:free",
            "proxy",
            1000,
            1_000_000,
            0,
            0,
            0,
            200,
            "0",
        )?;
    }

    // 定价缺失时不应回填
    assert_eq!(db.backfill_missing_usage_costs()?, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('kimi-k2-novel', 'Kimi K2 Novel', '0.6', '2.5')",
            [],
        )?;
    }

    // 按归一化 ID 精准回填，应命中以原始别名落库的行
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("kimi-k2-novel")?,
        1
    );

    let conn = lock_conn!(db.conn);
    let total_cost: String = conn.query_row(
        "SELECT total_cost_usd
         FROM proxy_request_logs WHERE request_id = 'openrouter-alias-zero-cost'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(total_cost, "0.600000");

    Ok(())
}

#[test]
fn test_backfill_missing_usage_costs_keeps_claude_fresh_input() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "claude-cache-fresh-input",
            "claude",
            "_session",
            "claude-haiku-4-5",
            "session_log",
            1000,
            100,
            0,
            200,
            0,
            200,
            "0",
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 1);

    let conn = lock_conn!(db.conn);
    let (input_cost, cache_read_cost, total_cost): (String, String, String) = conn.query_row(
        "SELECT input_cost_usd, cache_read_cost_usd, total_cost_usd
         FROM proxy_request_logs WHERE request_id = 'claude-cache-fresh-input'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(input_cost, "0.000100");
    assert_eq!(cache_read_cost, "0.000020");
    assert_eq!(total_cost, "0.000120");

    Ok(())
}

#[test]
fn test_get_usage_summary() -> Result<(), AppError> {
    let db = Database::memory()?;

    // 插入测试数据
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params!["req1", "p1", "claude", "claude-3", 100, 50, "0.01", 100, 200, 1000],
        )?;
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params!["req2", "p1", "claude", "claude-3", 200, 100, "0.02", 150, 200, 2000],
        )?;
    }

    let summary = db.get_usage_summary(None, None, None, None, None)?;
    assert_eq!(summary.total_requests, 2);
    assert_eq!(summary.success_rate, 100.0);

    Ok(())
}

#[test]
fn test_get_usage_summary_excludes_partial_rollup_boundary_days() -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 1, 1, 12, 0, 0);
    let end = local_ts(2024, 1, 3, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-01",
                "claude",
                "p1",
                "claude-3",
                10,
                10,
                1000,
                500,
                0,
                0,
                "1.00",
                100
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-02",
                "claude",
                "p1",
                "claude-3",
                20,
                19,
                2000,
                1000,
                0,
                0,
                "2.00",
                120
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-03",
                "claude",
                "p1",
                "claude-3",
                30,
                29,
                3000,
                1500,
                0,
                0,
                "3.00",
                140
            ],
        )?;
    }

    let summary = db.get_usage_summary(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(summary.total_requests, 20);
    assert_eq!(summary.total_input_tokens, 2000);
    assert_eq!(summary.total_output_tokens, 1000);

    Ok(())
}

#[test]
fn test_provider_and_model_filters_cover_detail_and_rollup() -> Result<(), AppError> {
    let db = Database::memory()?;
    let detail_ts = local_ts(2026, 6, 10, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES
             ('prov-a', 'claude', 'Packy', '{}'),
             ('prov-b', 'claude', 'DeepSeek', '{}')",
            [],
        )?;

        insert_usage_log(
            &conn,
            "a-1",
            "claude",
            "prov-a",
            "claude-sonnet-4-6",
            "proxy",
            detail_ts,
            100,
            10,
            0,
            0,
            200,
            "1.0",
        )?;
        insert_usage_log(
            &conn,
            "b-1",
            "claude",
            "prov-b",
            "deepseek-v3",
            "proxy",
            detail_ts,
            200,
            20,
            0,
            0,
            200,
            "2.0",
        )?;
        // 会话占位行：providers 表无此 id，展示名走 CASE 映射。
        insert_usage_log(
            &conn,
            "s-1",
            "claude",
            "_session",
            "claude-sonnet-4-6",
            "session_log",
            detail_ts,
            999,
            99,
            0,
            0,
            200,
            "0.5",
        )?;
        // 计价模型与请求模型不同的行：模型筛选必须按有效计价模型命中。
        insert_usage_log(
            &conn,
            "a-2",
            "claude",
            "prov-a",
            "alias-model",
            "proxy",
            detail_ts,
            50,
            5,
            0,
            0,
            200,
            "0.3",
        )?;
        conn.execute(
            "UPDATE proxy_request_logs SET pricing_model = 'real-model' WHERE request_id = 'a-2'",
            [],
        )?;

        // rollup 历史日行：无范围过滤时全部计入。
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES
            ('2026-06-08', 'claude', 'prov-a', 'claude-sonnet-4-6', 5, 5, 500, 50, 0, 0, '5.0', 100),
            ('2026-06-08', 'claude', 'prov-b', 'deepseek-v3', 7, 7, 700, 70, 0, 0, '7.0', 100)",
            [],
        )?;
    }

    // ① 汇总按 Provider 展示名过滤：明细 + rollup 都命中。
    let packy = db.get_usage_summary(None, None, None, Some("Packy"), None)?;
    assert_eq!(packy.total_requests, 7, "a-1 + a-2 + rollup 5");

    // ② 汇总按模型过滤（有效计价模型口径）。
    let deepseek = db.get_usage_summary(None, None, None, None, Some("deepseek-v3"))?;
    assert_eq!(deepseek.total_requests, 8, "b-1 + rollup 7");

    // ③ pricing_model 优先于 model：alias-model 查不到，real-model 查得到。
    let by_alias = db.get_usage_summary(None, None, None, None, Some("alias-model"))?;
    assert_eq!(by_alias.total_requests, 0);
    let by_real = db.get_usage_summary(None, None, None, None, Some("real-model"))?;
    assert_eq!(by_real.total_requests, 1);

    // ④ 会话占位行可按可读名选中。
    let session = db.get_usage_summary(None, None, None, Some("Claude (Session)"), None)?;
    assert_eq!(session.total_requests, 1);

    // ⑤ Provider 统计 + 模型过滤：只剩 DeepSeek 一行。
    let provider_stats = db.get_provider_stats(None, None, None, None, Some("deepseek-v3"))?;
    assert_eq!(provider_stats.len(), 1);
    assert_eq!(provider_stats[0].provider_name, "DeepSeek");
    assert_eq!(provider_stats[0].request_count, 8);

    // ⑥ 模型统计 + Provider 过滤：只剩 Packy 名下的模型。
    let model_stats = db.get_model_stats(None, None, None, Some("Packy"), None)?;
    let models: Vec<&str> = model_stats.iter().map(|m| m.model.as_str()).collect();
    assert!(models.contains(&"claude-sonnet-4-6"));
    assert!(models.contains(&"real-model"));
    assert!(!models.contains(&"deepseek-v3"));

    // ⑦ 分应用汇总（Hero 卡片数据源）同样受过滤影响。
    let by_app = db.get_usage_summary_by_app(None, None, Some("Packy"), None)?;
    assert_eq!(by_app.len(), 1);
    assert_eq!(by_app[0].app_type, "claude");
    assert_eq!(by_app[0].summary.total_requests, 7);

    // ⑧ 趋势（>24h 走天分桶 + rollup 分支）。
    let t_start = local_ts(2026, 6, 8, 0, 0, 0);
    let t_end = local_ts(2026, 6, 10, 23, 59, 0);
    let trends = db.get_daily_trends(Some(t_start), Some(t_end), None, Some("Packy"), None)?;
    let total_req: u64 = trends.iter().map(|d| d.request_count).sum();
    assert_eq!(total_req, 7, "明细 2 + rollup 5");

    // ⑨ 趋势 ≤24h 走小时分桶分支（?1/?2/?3 编号参数与追加过滤混用的路径），
    //    同时验证 Provider + 模型组合过滤。
    let h_start = local_ts(2026, 6, 10, 0, 0, 0);
    let h_end = local_ts(2026, 6, 10, 20, 0, 0);
    let hourly = db.get_daily_trends(
        Some(h_start),
        Some(h_end),
        None,
        Some("Packy"),
        Some("claude-sonnet-4-6"),
    )?;
    let hourly_req: u64 = hourly.iter().map(|d| d.request_count).sum();
    assert_eq!(hourly_req, 1, "仅 a-1 命中（a-2 计价模型不同）");

    // ⑩ 请求日志列表与下拉同口径：精确名 + 有效计价模型。
    let logs = db.get_request_logs(
        &LogFilters {
            provider_name: Some("Packy".to_string()),
            model: Some("real-model".to_string()),
            ..Default::default()
        },
        0,
        10,
    )?;
    assert_eq!(logs.total, 1);
    assert_eq!(logs.data[0].request_id, "a-2");

    Ok(())
}

#[test]
fn test_get_usage_summary_includes_end_day_rollup_for_minute_precision_end_time(
) -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 1, 1, 0, 0, 0);
    let end = local_ts(2024, 1, 2, 23, 59, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-01",
                "claude",
                "p1",
                "claude-3",
                10,
                10,
                1000,
                500,
                0,
                0,
                "1.00",
                100
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-02",
                "claude",
                "p1",
                "claude-3",
                20,
                19,
                2000,
                1000,
                0,
                0,
                "2.00",
                120
            ],
        )?;
    }

    let summary = db.get_usage_summary(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(summary.total_requests, 30);
    assert_eq!(summary.total_input_tokens, 3000);
    assert_eq!(summary.total_output_tokens, 1500);

    Ok(())
}

#[test]
fn test_effective_usage_dedup_prefers_proxy_for_session_sources() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "codex-proxy",
            "codex",
            "openai",
            "GPT-5.4",
            "proxy",
            10_000,
            100,
            20,
            10,
            7,
            200,
            "0.10",
        )?;
        insert_usage_log(
            &conn,
            "codex-session-dup",
            "codex",
            "_codex_session",
            "gpt-5.4",
            "codex_session",
            10_060,
            100,
            20,
            10,
            0,
            200,
            "0.10",
        )?;
        insert_usage_log(
            &conn,
            "claude-proxy",
            "claude",
            "openai-compatible",
            "claude-sonnet-4-5",
            "proxy",
            25_000,
            300,
            60,
            20,
            5,
            200,
            "0.30",
        )?;
        insert_usage_log(
            &conn,
            "claude-session-dup",
            "claude",
            "_session",
            "claude-sonnet-4-5",
            "session_log",
            25_060,
            300,
            60,
            20,
            5,
            200,
            "0.30",
        )?;
        insert_usage_log(
            &conn,
            "gemini-proxy",
            "gemini",
            "google",
            "gemini-2.5-pro",
            "proxy",
            20_000,
            200,
            40,
            30,
            0,
            200,
            "0.20",
        )?;
        insert_usage_log(
            &conn,
            "gemini-session-dup",
            "gemini",
            "_gemini_session",
            "gemini-2.5-pro",
            "gemini_session",
            20_060,
            200,
            40,
            30,
            0,
            200,
            "0.20",
        )?;
        insert_usage_log(
            &conn,
            "codex-session-only",
            "codex",
            "_codex_session",
            "gpt-5.4",
            "codex_session",
            30_000,
            50,
            5,
            0,
            0,
            200,
            "0.02",
        )?;
    }

    let summary = db.get_usage_summary(None, None, None, None, None)?;
    assert_eq!(summary.total_requests, 4);
    // codex-proxy contributes 100-10=90; gemini-proxy contributes 200-30=170
    // (both cache-inclusive providers). claude-proxy=300, codex-session-only=50.
    // 90 + 170 + 300 + 50 = 610.
    assert_eq!(summary.total_input_tokens, 610);
    assert_eq!(summary.total_output_tokens, 125);
    assert_eq!(summary.total_cache_read_tokens, 60);
    assert_eq!(summary.total_cache_creation_tokens, 12);
    // real_total = fresh_input(610) + output(125) + cache_create(12) + cache_read(60) = 807
    assert_eq!(summary.real_total_tokens, 807);
    // hit_rate = 60 / (610 + 12 + 60) = 60 / 682
    let expected_hit_rate = 60.0_f64 / 682.0_f64;
    assert!((summary.cache_hit_rate - expected_hit_rate).abs() < 1e-9);

    let trends = db.get_daily_trends(Some(0), Some(40_000), None, None, None)?;
    assert_eq!(trends.iter().map(|stat| stat.request_count).sum::<u64>(), 4);

    let provider_stats = db.get_provider_stats(None, None, None, None, None)?;
    assert_eq!(
        provider_stats
            .iter()
            .map(|stat| stat.request_count)
            .sum::<u64>(),
        4
    );
    assert!(provider_stats
        .iter()
        .any(|stat| stat.provider_id == "_codex_session" && stat.request_count == 1));
    assert!(!provider_stats
        .iter()
        .any(|stat| stat.provider_id == "_gemini_session"));
    assert!(!provider_stats
        .iter()
        .any(|stat| stat.provider_id == "_session"));

    let model_stats = db.get_model_stats(None, None, None, None, None)?;
    assert_eq!(
        model_stats
            .iter()
            .map(|stat| stat.request_count)
            .sum::<u64>(),
        4
    );

    let logs = db.get_request_logs(&LogFilters::default(), 0, 10)?;
    let request_ids: Vec<&str> = logs
        .data
        .iter()
        .map(|log| log.request_id.as_str())
        .collect();
    assert_eq!(logs.total, 4);
    assert!(request_ids.contains(&"codex-proxy"));
    assert!(request_ids.contains(&"claude-proxy"));
    assert!(request_ids.contains(&"gemini-proxy"));
    assert!(request_ids.contains(&"codex-session-only"));
    assert!(!request_ids.contains(&"codex-session-dup"));
    assert!(!request_ids.contains(&"claude-session-dup"));
    assert!(!request_ids.contains(&"gemini-session-dup"));

    let breakdown = crate::services::session_usage::get_data_source_breakdown(&db)?;
    let proxy_count = breakdown
        .iter()
        .find(|item| item.data_source == "proxy")
        .map(|item| item.request_count);
    let codex_session_count = breakdown
        .iter()
        .find(|item| item.data_source == "codex_session")
        .map(|item| item.request_count);
    let gemini_session_count = breakdown
        .iter()
        .find(|item| item.data_source == "gemini_session")
        .map(|item| item.request_count);
    let session_log_count = breakdown
        .iter()
        .find(|item| item.data_source == "session_log")
        .map(|item| item.request_count);
    assert_eq!(proxy_count, Some(3));
    assert_eq!(codex_session_count, Some(1));
    assert_eq!(gemini_session_count, None);
    assert_eq!(session_log_count, None);

    Ok(())
}

#[test]
fn test_effective_usage_dedup_keeps_non_matching_session_rows() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "proxy-base",
            "codex",
            "openai",
            "gpt-5.4",
            "proxy",
            10_000,
            100,
            20,
            10,
            0,
            200,
            "0.10",
        )?;
        insert_usage_log(
            &conn,
            "session-outside-window",
            "codex",
            "_codex_session",
            "gpt-5.4",
            "codex_session",
            10_601,
            100,
            20,
            10,
            0,
            200,
            "0.10",
        )?;
        insert_usage_log(
            &conn,
            "session-token-mismatch",
            "codex",
            "_codex_session",
            "gpt-5.4",
            "codex_session",
            10_060,
            101,
            20,
            10,
            0,
            200,
            "0.10",
        )?;
        insert_usage_log(
            &conn,
            "session-app-mismatch",
            "gemini",
            "_gemini_session",
            "gpt-5.4",
            "gemini_session",
            10_060,
            100,
            20,
            10,
            0,
            200,
            "0.10",
        )?;
        insert_usage_log(
            &conn,
            "session-model-mismatch",
            "codex",
            "_codex_session",
            "different-model",
            "codex_session",
            10_060,
            100,
            20,
            10,
            0,
            200,
            "0.10",
        )?;
        insert_usage_log(
            &conn,
            "proxy-error",
            "codex",
            "openai",
            "gpt-5.4",
            "proxy",
            20_000,
            300,
            60,
            0,
            0,
            500,
            "0.00",
        )?;
        insert_usage_log(
            &conn,
            "session-matches-error-proxy",
            "codex",
            "_codex_session",
            "gpt-5.4",
            "codex_session",
            20_060,
            300,
            60,
            0,
            0,
            200,
            "0.30",
        )?;
        insert_usage_log(
            &conn,
            "claude-proxy-cache-creation",
            "claude",
            "anthropic",
            "claude-sonnet-4-5",
            "proxy",
            30_000,
            100,
            20,
            10,
            5,
            200,
            "0.10",
        )?;
        insert_usage_log(
            &conn,
            "claude-session-cache-creation-mismatch",
            "claude",
            "_session",
            "claude-sonnet-4-5",
            "session_log",
            30_060,
            100,
            20,
            10,
            0,
            200,
            "0.10",
        )?;
    }

    let summary = db.get_usage_summary(None, None, None, None, None)?;
    assert_eq!(summary.total_requests, 9);

    let logs = db.get_request_logs(&LogFilters::default(), 0, 10)?;
    let request_ids: Vec<&str> = logs
        .data
        .iter()
        .map(|log| log.request_id.as_str())
        .collect();
    assert_eq!(logs.total, 9);
    assert!(request_ids.contains(&"session-outside-window"));
    assert!(request_ids.contains(&"session-token-mismatch"));
    assert!(request_ids.contains(&"session-app-mismatch"));
    assert!(request_ids.contains(&"session-model-mismatch"));
    assert!(request_ids.contains(&"session-matches-error-proxy"));
    assert!(request_ids.contains(&"claude-session-cache-creation-mismatch"));

    Ok(())
}

#[test]
fn test_get_model_stats() -> Result<(), AppError> {
    let db = Database::memory()?;

    // 插入测试数据
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "req1",
                "p1",
                "claude",
                "claude-3-sonnet",
                100,
                50,
                "0.01",
                100,
                200,
                1000
            ],
        )?;
    }

    let stats = db.get_model_stats(None, None, None, None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].model, "claude-3-sonnet");
    assert_eq!(stats[0].request_count, 1);

    Ok(())
}

#[test]
fn test_get_provider_stats_with_time_filter() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params!["old", "p1", "claude", "claude-3", 100, 50, "0.01", 100, 200, 1000],
        )?;
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params!["new", "p1", "claude", "claude-3", 200, 75, "0.02", 120, 200, 2000],
        )?;
    }

    let stats = db.get_provider_stats(Some(1500), Some(2500), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].provider_id, "p1");
    assert_eq!(stats[0].request_count, 1);
    assert_eq!(stats[0].total_tokens, 275);

    Ok(())
}

#[test]
fn test_get_provider_stats_labels_opencode_session_provider() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "opencode-session",
            "opencode",
            "_opencode_session",
            "opencode-model",
            "opencode_session",
            1000,
            100,
            50,
            0,
            0,
            200,
            "0.01",
        )?;
    }

    let stats = db.get_provider_stats(None, None, Some("opencode"), None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].provider_id, "_opencode_session");
    assert_eq!(stats[0].provider_name, "OpenCode (Session)");

    Ok(())
}

#[test]
fn test_get_provider_stats_excludes_partial_rollup_boundary_days() -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 2, 1, 12, 0, 0);
    let end = local_ts(2024, 2, 3, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-02-01",
                "claude",
                "p-rollup",
                "claude-3",
                5,
                5,
                500,
                250,
                0,
                0,
                "0.50",
                100
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-02-02",
                "claude",
                "p-rollup",
                "claude-3",
                8,
                7,
                800,
                400,
                0,
                0,
                "0.80",
                120
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-02-03",
                "claude",
                "p-rollup",
                "claude-3",
                12,
                11,
                1200,
                600,
                0,
                0,
                "1.20",
                140
            ],
        )?;
    }

    let stats = db.get_provider_stats(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].provider_id, "p-rollup");
    assert_eq!(stats[0].request_count, 8);
    assert_eq!(stats[0].total_tokens, 1200);

    Ok(())
}

#[test]
fn test_get_daily_trends_respects_shorter_than_24_hours() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "req-short",
                "p1",
                "claude",
                "claude-3",
                100,
                50,
                "0.01",
                100,
                200,
                10_800
            ],
        )?;
    }

    let stats = db.get_daily_trends(Some(0), Some(15 * 60 * 60), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 15);
    assert_eq!(stats[3].request_count, 1);

    Ok(())
}

#[test]
fn test_get_daily_trends_groups_ranges_longer_than_24_hours_by_local_day() -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 3, 1, 12, 0, 0);
    let end = local_ts(2024, 3, 3, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "day-1-detail",
                "p1",
                "claude",
                "claude-3",
                100,
                50,
                "0.01",
                100,
                200,
                local_ts(2024, 3, 1, 13, 0, 0)
            ],
        )?;
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "day-3-detail",
                "p1",
                "claude",
                "claude-3",
                200,
                75,
                "0.02",
                110,
                200,
                local_ts(2024, 3, 3, 10, 0, 0)
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-03-02",
                "claude",
                "p1",
                "claude-3",
                4,
                4,
                400,
                200,
                0,
                0,
                "0.40",
                120
            ],
        )?;
    }

    let stats = db.get_daily_trends(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 3);
    assert_eq!(stats[0].request_count, 1);
    assert_eq!(stats[0].total_tokens, 150);
    assert_eq!(stats[1].request_count, 4);
    assert_eq!(stats[1].total_tokens, 600);
    assert_eq!(stats[2].request_count, 1);
    assert_eq!(stats[2].total_tokens, 275);

    Ok(())
}

#[test]
fn test_get_model_stats_excludes_partial_rollup_boundary_days() -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 4, 1, 12, 0, 0);
    let end = local_ts(2024, 4, 3, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-04-01",
                "claude",
                "p1",
                "claude-3-haiku",
                6,
                6,
                600,
                300,
                0,
                0,
                "0.60",
                100
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-04-02",
                "claude",
                "p1",
                "claude-3-haiku",
                9,
                8,
                900,
                450,
                0,
                0,
                "0.90",
                110
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-04-03",
                "claude",
                "p1",
                "claude-3-haiku",
                12,
                11,
                1200,
                600,
                0,
                0,
                "1.20",
                130
            ],
        )?;
    }

    let stats = db.get_model_stats(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].model, "claude-3-haiku");
    assert_eq!(stats[0].request_count, 9);
    assert_eq!(stats[0].total_tokens, 1350);

    Ok(())
}

#[test]
fn test_strip_model_date_suffix_is_utf8_safe() {
    assert_eq!(
        strip_model_date_suffix("模型-2026-05-14").as_deref(),
        Some("模型")
    );
    assert_eq!(strip_model_date_suffix("abc🚀12345678"), None);
}

#[test]
fn test_strip_model_date_suffix_handles_six_digit_yymmdd() {
    // 火山方舟 6 位 YYMMDD 后缀应被剥离（doubao 全系都用这种格式）。
    assert_eq!(
        strip_model_date_suffix("doubao-seed-2-1-pro-260628").as_deref(),
        Some("doubao-seed-2-1-pro")
    );
    assert_eq!(
        strip_model_date_suffix("doubao-seed-1-6-250615").as_deref(),
        Some("doubao-seed-1-6")
    );
    // 8 位 YYYYMMDD 仍照旧剥离。
    assert_eq!(
        strip_model_date_suffix("claude-3-5-sonnet-20241022").as_deref(),
        Some("claude-3-5-sonnet")
    );
    // 月/日非法的 6 位尾巴（版本号等）不剥离，避免误伤。
    assert_eq!(strip_model_date_suffix("foo-bar-123456"), None); // 月=34
    assert_eq!(strip_model_date_suffix("widget-209900"), None); // 月=99
    assert_eq!(strip_model_date_suffix("gizmo-251200"), None); // 日=00
}

#[test]
fn test_pricing_resolves_volcengine_dated_model_to_bare_seed_row() -> Result<(), AppError> {
    // 回归：火山真实用量带 6 位日期后缀（doubao-seed-2-1-pro-260628），
    // 必须能归一化命中定价表里的裸名 seed 行（doubao-seed-2-1-pro），否则成本显示 $0。
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);

    conn.execute(
        "INSERT OR REPLACE INTO model_pricing (
            model_id, display_name, input_cost_per_million, output_cost_per_million,
            cache_read_cost_per_million, cache_creation_cost_per_million
        ) VALUES ('doubao-seed-2-1-pro', 'Doubao Seed 2.1 Pro', '0.84', '4.2', '0.17', '0')",
        [],
    )?;

    let row = find_model_pricing_row(&conn, "doubao-seed-2-1-pro-260628")?;
    assert!(
        row.is_some(),
        "带日期的火山模型应通过 6 位日期剥离命中裸名定价行"
    );
    let (input, output, ..) = row.unwrap();
    assert_eq!(input, "0.84");
    assert_eq!(output, "4.2");

    Ok(())
}

#[test]
fn test_prefix_pricing_does_not_match_short_base_model_to_variant() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);

    conn.execute("DELETE FROM model_pricing WHERE model_id LIKE 'gpt-5%'", [])?;
    for (model_id, display_name) in [("gpt-5-mini", "GPT-5 Mini"), ("gpt-5-pro", "GPT-5 Pro")] {
        conn.execute(
            "INSERT INTO model_pricing (
                model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
            ) VALUES (?1, ?2, '1', '2', '0', '0')",
            params![model_id, display_name],
        )?;
    }

    let result = find_model_pricing_row(&conn, "gpt-5")?;
    assert!(
        result.is_none(),
        "缺少 gpt-5 基础定价时，不应前缀误匹配到 gpt-5-mini/gpt-5-pro"
    );

    Ok(())
}

#[test]
fn test_model_pricing_matching() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);

    // 准备额外定价数据，覆盖前缀/后缀清洗场景
    conn.execute(
        "INSERT OR REPLACE INTO model_pricing (
            model_id, display_name, input_cost_per_million, output_cost_per_million,
            cache_read_cost_per_million, cache_creation_cost_per_million
        ) VALUES (?, ?, ?, ?, ?, ?)",
        params![
            "claude-haiku-4.5",
            "Claude Haiku 4.5",
            "1.0",
            "2.0",
            "0.0",
            "0.0"
        ],
    )?;

    // 测试精确匹配（seed_model_pricing 已预置 claude-sonnet-4-5-20250929）
    let result = find_model_pricing_row(&conn, "claude-sonnet-4-5-20250929")?;
    assert!(
        result.is_some(),
        "应该能精确匹配 claude-sonnet-4-5-20250929"
    );

    // 清洗：去除前缀和冒号后缀
    let result = find_model_pricing_row(&conn, "anthropic/claude-haiku-4.5")?;
    assert!(
        result.is_some(),
        "带前缀的模型 anthropic/claude-haiku-4.5 应能匹配到 claude-haiku-4.5"
    );
    let result = find_model_pricing_row(&conn, "moonshotai/kimi-k2-0905:exa")?;
    assert!(
        result.is_some(),
        "带前缀+冒号后缀的模型应清洗后匹配到 kimi-k2-0905"
    );

    // 清洗：@ 替换为 -（seed_model_pricing 已预置 gpt-5.2-codex-low）
    let result = find_model_pricing_row(&conn, "gpt-5.2-codex@low")?;
    assert!(
        result.is_some(),
        "带 @ 分隔符的模型 gpt-5.2-codex@low 应能匹配到 gpt-5.2-codex-low"
    );
    let result = find_model_pricing_row(&conn, "OpenAI/GPT-5.5@HIGH")?;
    assert!(
        result.is_some(),
        "大小写混合的 GPT-5.5 模型应能归一化匹配到 gpt-5.5-high"
    );
    let result = find_model_pricing_row(&conn, "OpenAI/GPT-5.5-2026-05-14")?;
    assert!(
        result.is_some(),
        "OpenAI 日期后缀模型应能回退到 gpt-5.5 基础定价"
    );
    let result = find_model_pricing_row(&conn, "google/gemini-3-pro-preview-20260514")?;
    assert!(
        result.is_some(),
        "Gemini 日期后缀模型应能回退到 gemini-3-pro-preview 基础定价"
    );

    // Claude Desktop route 短 ID：应通过前缀匹配到带日期的定价
    let result = find_model_pricing_row(&conn, "claude-haiku-4-5")?;
    assert!(
        result.is_some(),
        "Claude Desktop 短路由 claude-haiku-4-5 应能匹配到 claude-haiku-4-5-20251001"
    );
    let result = find_model_pricing_row(&conn, "anthropic/claude-opus-4.8")?;
    assert!(
        result.is_some(),
        "聚合商点号格式 anthropic/claude-opus-4.8 应能匹配到 claude-opus-4-8"
    );

    // Claude Desktop 旧版/异常包装的非 Anthropic route：claude-gpt-5.5 → gpt-5.5
    let result = find_model_pricing_row(&conn, "claude-gpt-5.5")?;
    assert!(
        result.is_some(),
        "带 claude- 包装的非 Anthropic 模型应能剥离后匹配到真实模型定价"
    );

    // Bedrock/Vertex 常见形态：provider 前缀 + -vN 后缀 + :0 修饰
    let result = find_model_pricing_row(&conn, "global.anthropic.claude-haiku-4-5-20251001-v1:0")?;
    assert!(
        result.is_some(),
        "Bedrock/Vertex 风格 Claude 模型 ID 应能归一化到基础 Claude 模型定价"
    );
    let result = find_model_pricing_row(&conn, "global.anthropic.claude-opus-4-8-v1:0")?;
    assert!(
        result.is_some(),
        "Bedrock 风格 Claude Opus 4.8 模型 ID 应能归一化到基础 Claude 模型定价"
    );
    let result = find_model_pricing_row(&conn, "claude-opus-4-8@20260527")?;
    assert!(
        result.is_some(),
        "Vertex 风格 Claude Opus 4.8 模型 ID 应能归一化到基础 Claude 模型定价"
    );

    // Reasoning effort 后缀：没有专门价格时回退到基础模型
    let result = find_model_pricing_row(&conn, "gpt-5.4@low")?;
    assert!(
        result.is_some(),
        "缺少专门 effort 价格时应回退到 gpt-5.4 基础模型定价"
    );

    // Kimi Code 是订阅/额度模型，不应伪装成公开按 token 计费模型
    let result = find_model_pricing_row(&conn, "kimi-for-coding")?;
    assert!(result.is_none(), "kimi-for-coding 没有固定 token 单价");

    // 测试不存在的模型
    let result = find_model_pricing_row(&conn, "unknown-model-123")?;
    assert!(result.is_none(), "不应该匹配不存在的模型");

    Ok(())
}

#[test]
fn test_prefix_pricing_escapes_like_wildcards() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    conn.execute(
        "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
         VALUES ('gpt-4o-wild-2024-08-06', 'Wildcard Probe', '9', '9')",
        [],
    )?;

    // `_` must be literal: `gpt_4o` / `gpt-4o_wild` never match `gpt-4o-…` rows.
    assert!(query_model_pricing_prefix(&conn, "gpt_4o")?.is_none());
    assert!(query_model_pricing_prefix(&conn, "gpt-4o_wild")?.is_none());
    assert!(find_model_pricing_row(&conn, "gpt-4o_wild-2024")?.is_none());
    // `%` must be literal too.
    assert!(query_model_pricing_prefix(&conn, "gpt%")?.is_none());
    // The real prefix still matches.
    assert_eq!(
        query_model_pricing_prefix(&conn, "gpt-4o-wild")?.map(|row| row.0),
        Some("9".to_string())
    );
    assert_eq!(escape_like(r"a_b%c\d"), r"a\_b\%c\\d");
    Ok(())
}

fn query_plan(conn: &Connection, sql: &str, params: &[&dyn rusqlite::ToSql]) -> String {
    let mut stmt = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .expect("explain");
    let rows = stmt
        .query_map(params, |row| row.get::<_, String>(3))
        .expect("plan rows");
    rows.map(|r| r.expect("plan row"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// CCS-515: the provider-limit window query uses indexes for both the
/// detail logs (provider + created_at range) and the rollups (date range).
#[test]
fn test_provider_limit_query_uses_indexes() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    let window = LocalWindow::month(Local::now().date_naive());
    let plan = query_plan(
        &conn,
        PROVIDER_COST_IN_RANGE_SQL,
        &[
            &"p1",
            &"claude",
            &window.start_ts,
            &window.end_ts,
            &window.start_day,
            &window.end_day,
        ],
    );
    assert!(
        plan.contains("proxy_request_logs USING INDEX idx_request_logs_provider_created")
            && plan.contains("created_at>? AND created_at<?"),
        "detail logs must use the provider/created_at index:\n{plan}"
    );
    assert!(
        plan.contains("usage_daily_rollups USING INDEX") && plan.contains("date>? AND date<?"),
        "rollups must use the date index:\n{plan}"
    );
    assert!(!plan.contains("SCAN proxy_request_logs"), "{plan}");
    assert!(!plan.contains("SCAN usage_daily_rollups"), "{plan}");
    Ok(())
}

#[test]
fn test_local_windows_cover_day_and_month() {
    let day = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
    let w = LocalWindow::day(day);
    assert_eq!(w.start_day, "2026-12-31");
    assert_eq!(w.end_day, "2027-01-01");
    assert_eq!(w.start_ts, local_ts(2026, 12, 31, 0, 0, 0));
    assert_eq!(w.end_ts, local_ts(2027, 1, 1, 0, 0, 0));

    let m = LocalWindow::month(NaiveDate::from_ymd_opt(2026, 2, 14).unwrap());
    assert_eq!(m.start_day, "2026-02-01");
    assert_eq!(m.end_day, "2026-03-01");
    assert_eq!(m.start_ts, local_ts(2026, 2, 1, 0, 0, 0));
    assert_eq!(m.end_ts, local_ts(2026, 3, 1, 0, 0, 0));
}

/// Limits count today's / this month's detail rows and rollups only.
#[test]
fn test_check_provider_limits_windows() -> Result<(), AppError> {
    let db = Database::memory()?;
    let now = Local::now();
    let today = now.date_naive();
    let month = LocalWindow::month(today);
    let day = LocalWindow::day(today);
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES ('p-limit', 'claude', 'P', '{}', '{\"limitDailyUsd\":\"1\",\"limitMonthlyUsd\":\"100\"}')",
            [],
        )?;
        // today (detail)
        insert_usage_log(
            &conn,
            "today",
            "claude",
            "p-limit",
            "m",
            "proxy",
            day.start_ts + 1,
            1,
            1,
            0,
            0,
            200,
            "1.5",
        )?;
        // earlier this month (detail) when today is not the 1st
        if day.start_ts > month.start_ts {
            insert_usage_log(
                &conn,
                "this-month",
                "claude",
                "p-limit",
                "m",
                "proxy",
                month.start_ts,
                1,
                1,
                0,
                0,
                200,
                "2",
            )?;
        }
        // last month (detail): excluded everywhere
        insert_usage_log(
            &conn,
            "last-month",
            "claude",
            "p-limit",
            "m",
            "proxy",
            month.start_ts - 1,
            1,
            1,
            0,
            0,
            200,
            "50",
        )?;
        // other provider: excluded
        insert_usage_log(
            &conn,
            "other",
            "claude",
            "p-other",
            "m",
            "proxy",
            day.start_ts + 1,
            1,
            1,
            0,
            0,
            200,
            "7",
        )?;
        // rollups: today counts for both; the day before the month does not
        conn.execute(
            "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, total_cost_usd)
             VALUES (?1, 'claude', 'p-limit', 'm', '0.25')",
            [&day.start_day],
        )?;
        let before_month = (NaiveDate::parse_from_str(&month.start_day, "%Y-%m-%d").unwrap()
            - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
        conn.execute(
            "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, total_cost_usd)
             VALUES (?1, 'claude', 'p-limit', 'm', '30')",
            [&before_month],
        )?;
    }

    let status = db.check_provider_limits("p-limit", "claude")?;
    assert_eq!(status.daily_usage, "1.750000");
    assert!(status.daily_exceeded);
    let expected_month = if day.start_ts > month.start_ts {
        "3.750000"
    } else {
        "1.750000"
    };
    assert_eq!(status.monthly_usage, expected_month);
    assert!(!status.monthly_exceeded);
    Ok(())
}

/// CCS-515: a full backfill with unchanged pricing and no new rows reads
/// no log rows; new rows and pricing changes are still picked up.
#[test]
fn test_startup_backfill_is_noop_when_pricing_unchanged() -> Result<(), AppError> {
    let db = Database::memory()?;
    let unpriced = |conn: &Connection, id: &str| {
        insert_usage_log(
            conn,
            id,
            "claude",
            "p1",
            "noop-probe-unpriced",
            "proxy",
            1000,
            1_000_000,
            0,
            0,
            0,
            200,
            "0",
        )
    };
    {
        let conn = lock_conn!(db.conn);
        for i in 0..3 {
            unpriced(&conn, &format!("unpriced-{i}"))?;
        }
    }

    let run = || -> Result<BackfillStats, AppError> {
        let conn = lock_conn!(db.conn);
        Database::run_cost_backfill(&conn, None)
    };

    let first = run()?;
    assert_eq!(first.examined, 3);
    assert_eq!(first.updated, 0);

    // Pricing unchanged, nothing new: no-op.
    assert_eq!(run()?, BackfillStats::default());
    assert_eq!(db.backfill_missing_usage_costs()?, 0);

    // A new row is examined on its own.
    {
        let conn = lock_conn!(db.conn);
        unpriced(&conn, "unpriced-new")?;
    }
    assert_eq!(
        run()?,
        BackfillStats {
            examined: 1,
            updated: 0
        }
    );
    assert_eq!(run()?, BackfillStats::default());

    // Pricing changes: every pending row is re-examined and priced.
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('noop-probe-unpriced', 'Probe', '2', '0')",
            [],
        )?;
    }
    assert_eq!(
        run()?,
        BackfillStats {
            examined: 4,
            updated: 4
        }
    );
    assert_eq!(run()?, BackfillStats::default());

    let conn = lock_conn!(db.conn);
    let total: String = conn.query_row(
        "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = 'unpriced-new'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(total, "2.000000");
    Ok(())
}

#[test]
fn test_pricing_table_version_tracks_price_changes() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    let v1 = pricing_table_version(&conn)?;
    assert_eq!(v1, pricing_table_version(&conn)?);
    conn.execute(
        "UPDATE model_pricing SET output_cost_per_million = '999'
         WHERE model_id = (SELECT model_id FROM model_pricing LIMIT 1)",
        [],
    )?;
    assert_ne!(v1, pricing_table_version(&conn)?);
    Ok(())
}

/// Deterministic xorshift64* generator for the property test below.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn tokens(&mut self) -> u32 {
        // Mix of zero, small and large counts.
        match self.below(4) {
            0 => 0,
            1 => self.below(1_000) as u32,
            2 => self.below(200_000) as u32,
            _ => self.below(5_000_000) as u32,
        }
    }

    fn price(&mut self) -> String {
        // Up to 4 decimal places, 0 .. 150 USD per million tokens.
        let cents = self.below(1_500_000);
        format!("{}.{:04}", cents / 10_000, cents % 10_000)
    }
}

/// CCS-604 property: for any row, the cost written by the backfill equals the
/// cost the live proxy path (`CostCalculator::calculate_for_app`, as used by
/// `UsageLogger::log_with_calculation`) computes for the same usage, pricing
/// and multiplier — rounded to the backfill's 6-decimal storage format.
#[test]
fn prop_backfill_cost_equals_live_cost() -> Result<(), AppError> {
    use crate::proxy::usage::calculator::CostCalculator;
    use crate::proxy::usage::logger::{RequestLog, UsageLogger};
    use crate::proxy::usage::parser::TokenUsage;
    use rust_decimal::Decimal;

    const APPS: &[&str] = &[
        "claude",
        "claude-desktop",
        "codex",
        "gemini",
        "grokbuild",
        "opencode",
        "openclaw",
    ];
    const MULTIPLIERS: &[&str] = &["1", "0.5", "1.25", "2", "0.137", "3.3333"];
    const CASES: usize = 400;

    let db = Database::memory()?;
    let logger = UsageLogger::new(&db);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut expected = Vec::with_capacity(CASES);

    for i in 0..CASES {
        let app_type = APPS[rng.below(APPS.len() as u64) as usize];
        let model = format!("prop-model-{i}");
        let prices = [rng.price(), rng.price(), rng.price(), rng.price()];
        let pricing = ModelPricing::from_strings(&prices[0], &prices[1], &prices[2], &prices[3])
            .expect("valid prices");
        let multiplier =
            Decimal::from_str(MULTIPLIERS[rng.below(MULTIPLIERS.len() as u64) as usize])
                .expect("valid multiplier");
        let mut usage = TokenUsage {
            input_tokens: rng.tokens(),
            output_tokens: rng.tokens(),
            cache_read_tokens: rng.tokens(),
            cache_creation_tokens: rng.tokens(),
            ..Default::default()
        };
        if usage.input_tokens == 0 && usage.output_tokens == 0 {
            usage.output_tokens = 1; // the backfill only touches rows with usage
        }

        // What the live path would have recorded with pricing available.
        let live = CostCalculator::calculate_for_app(app_type, &usage, &pricing, multiplier);
        expected.push((format!("prop-{i}"), live));

        // The same request recorded while the model was still unpriced.
        logger.log_request(&RequestLog {
            request_id: format!("prop-{i}"),
            provider_id: "prop-provider".to_string(),
            app_type: app_type.to_string(),
            model: model.clone(),
            request_model: model.clone(),
            pricing_model: model.clone(),
            usage,
            cost: None,
            latency_ms: 1,
            first_token_ms: None,
            status_code: 200,
            error_message: None,
            session_id: None,
            provider_type: None,
            is_streaming: false,
            cost_multiplier: multiplier.to_string(),
        })?;

        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million,
                output_cost_per_million, cache_read_cost_per_million, cache_creation_cost_per_million)
             VALUES (?1, ?1, ?2, ?3, ?4, ?5)",
            params![model, prices[0], prices[1], prices[2], prices[3]],
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, CASES as u64);

    let conn = lock_conn!(db.conn);
    for (request_id, live) in expected {
        let stored: (String, String, String, String, String) = conn.query_row(
            "SELECT input_cost_usd, output_cost_usd, cache_read_cost_usd,
                    cache_creation_cost_usd, total_cost_usd
             FROM proxy_request_logs WHERE request_id = ?1",
            [&request_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )?;
        let want = (
            format!("{:.6}", live.input_cost),
            format!("{:.6}", live.output_cost),
            format!("{:.6}", live.cache_read_cost),
            format!("{:.6}", live.cache_creation_cost),
            format!("{:.6}", live.total_cost),
        );
        assert_eq!(stored, want, "{request_id}");
    }
    Ok(())
}

/// CCS-710: provider stats carry the cache hit rate, from detail logs and
/// rollups alike.
#[test]
fn test_get_provider_stats_reports_cache_hit_rate() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        // Fresh input 100, cache read 300, cache creation 100 → 300/500.
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                total_cost_usd, latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params!["r1", "cached", "claude", "m", 100, 10, 300, 100, "0", 100, 200, 1000],
        )?;
        // Same counters arriving through a rollup row.
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model, request_count, success_count,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens
            ) VALUES ('1970-01-01', 'claude', 'cached', 'm', 1, 1, 100, 10, 300, 100)",
            [],
        )?;
        // No cacheable input at all → 0.
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params!["r2", "plain", "claude", "m", 0, 10, "0", 100, 200, 1000],
        )?;
    }
    let stats = db.get_provider_stats(None, None, None, None, None)?;
    let cached = stats.iter().find(|s| s.provider_id == "cached").unwrap();
    assert_eq!(cached.request_count, 2);
    assert!(
        (cached.cache_hit_rate - 0.6).abs() < 1e-9,
        "{}",
        cached.cache_hit_rate
    );
    let plain = stats.iter().find(|s| s.provider_id == "plain").unwrap();
    assert_eq!(plain.cache_hit_rate, 0.0);
    let json = serde_json::to_value(cached).unwrap();
    assert!(json.get("cacheHitRate").is_some());
    Ok(())
}
