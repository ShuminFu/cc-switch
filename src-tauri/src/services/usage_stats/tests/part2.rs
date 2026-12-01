//! Second half of the usage_stats tests (CCS-607).

use super::*;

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
        // CCS-1004: part of the cache writes may be 1-hour writes.
        usage.cache_creation_1h_tokens =
            rng.below(u64::from(usage.cache_creation_tokens) + 1) as u32;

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
            inbound_key_id: None,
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

/// CCS-1004: the 1-hour share of the cache writes is stored with the row,
/// so a backfilled row prices 1,000 1-hour tokens at the 1-hour rate
/// (2x input) and a mixed 5 m / 1 h row is split, as the live path does.
#[test]
fn backfill_prices_stored_one_hour_cache_writes_at_the_one_hour_rate() -> Result<(), AppError> {
    use crate::proxy::usage::logger::{RequestLog, UsageLogger};
    use crate::proxy::usage::parser::TokenUsage;

    let db = Database::memory()?;
    let logger = UsageLogger::new(&db);
    for (id, cache_creation, one_hour) in [("one-hour", 1_000, 1_000), ("mixed", 1_000, 400)] {
        logger.log_request(&RequestLog {
            request_id: id.to_string(),
            provider_id: "p".to_string(),
            app_type: "claude".to_string(),
            model: "cache-model".to_string(),
            request_model: "cache-model".to_string(),
            pricing_model: "cache-model".to_string(),
            usage: TokenUsage {
                output_tokens: 1,
                cache_creation_tokens: cache_creation,
                cache_creation_1h_tokens: one_hour,
                ..Default::default()
            },
            cost: None,
            latency_ms: 1,
            first_token_ms: None,
            status_code: 200,
            error_message: None,
            session_id: None,
            provider_type: None,
            is_streaming: false,
            cost_multiplier: "1".to_string(),
            inbound_key_id: None,
        })?;
    }
    {
        let conn = lock_conn!(db.conn);
        let stored: i64 = conn.query_row(
            "SELECT cache_creation_1h_tokens FROM proxy_request_logs WHERE request_id = 'mixed'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(stored, 400);
        // Input $10 / M (1-hour writes $20 / M), 5-minute writes $12.50 / M.
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million,
                output_cost_per_million, cache_read_cost_per_million, cache_creation_cost_per_million)
             VALUES ('cache-model', 'cache-model', '10', '0', '1', '12.5')",
            [],
        )?;
    }
    assert_eq!(db.backfill_missing_usage_costs()?, 2);
    let conn = lock_conn!(db.conn);
    let cost = |id: &str| -> String {
        conn.query_row(
            "SELECT cache_creation_cost_usd FROM proxy_request_logs WHERE request_id = ?1",
            [id],
            |row| row.get(0),
        )
        .unwrap()
    };
    // 1,000 x $20 / M.
    assert_eq!(cost("one-hour"), "0.020000");
    // 600 x $12.50 / M + 400 x $20 / M.
    assert_eq!(cost("mixed"), "0.015500");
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
