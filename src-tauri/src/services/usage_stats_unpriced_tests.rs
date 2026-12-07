//! Tests for listing models that were used without a matching price.

use super::*;
use crate::services::sql_helpers::INPUT_TOKEN_SEMANTICS_TOTAL;

/// One detail row: `(request_id, app_type, model, request_model, pricing_model,
/// data_source, created_at, [input, output, cache_read, cache_creation], status, cost,
/// multiplier)`.
type Row<'a> = (
    &'a str,
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    &'a str,
    i64,
    [i64; 4],
    i64,
    &'a str,
    &'a str,
);

fn insert_rows(conn: &Connection, rows: &[Row<'_>]) -> Result<(), AppError> {
    for (
        request_id,
        app_type,
        model,
        request_model,
        pricing_model,
        data_source,
        created_at,
        [input, output, cache_read, cache_creation],
        status,
        cost,
        multiplier,
    ) in rows
    {
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model, pricing_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_token_semantics, total_cost_usd, cost_multiplier, latency_ms,
                status_code, created_at, data_source
            ) VALUES (?1, 'p1', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 100, ?13, ?14, ?15)",
            params![
                request_id,
                app_type,
                model,
                request_model,
                pricing_model,
                input,
                output,
                cache_read,
                cache_creation,
                INPUT_TOKEN_SEMANTICS_TOTAL,
                cost,
                multiplier,
                status,
                created_at,
                data_source,
            ],
        )?;
    }
    Ok(())
}

fn unpriced(
    model: &str,
    pricing_id: &str,
    app_types: &[&str],
    request_count: u64,
    total_tokens: u64,
    last_seen: i64,
) -> UnpricedModel {
    UnpricedModel {
        model: model.to_string(),
        pricing_id: pricing_id.to_string(),
        app_types: app_types.iter().map(|app| app.to_string()).collect(),
        request_count,
        total_tokens,
        last_seen,
    }
}

#[rustfmt::skip]
const ROWS: &[Row<'static>] = &[
    // Priced under its persisted pricing_model, not the echoed model.
    ("pm-1", "claude", "x-m", Some("x-m"), Some("x-pm"), "proxy", 1_000, [9_000, 1_000, 0, 0], 200, "0", "1"),
    // Codex input includes the 400 cached tokens: 600 fresh + 100 out + 400 cached.
    ("pm-2", "codex", "other-echo", None, Some("x-pm"), "proxy", 1_100, [1_000, 100, 400, 0], 200, "0", "1.5"),
    // Placeholder model: the backfill prices it by request_model.
    ("rm-1", "claude", "unknown", Some("y-model"), None, "proxy", 1_200, [2_000, 0, 0, 0], 200, "0", "1"),
    // No usable pricing basis at all.
    ("ph-1", "claude", "unknown", Some("unknown"), None, "proxy", 1_300, [500, 0, 0, 0], 200, "0", "1"),
    ("ph-2", "claude", "", None, Some(""), "proxy", 1_300, [500, 0, 0, 0], 200, "0", "1"),
    // Failed request, zero multiplier, no usage, already costed: not missing a price.
    ("fail-1", "claude", "fail-model", None, None, "proxy", 1_400, [700, 0, 0, 0], 500, "0", "1"),
    ("mult-0", "claude", "free-multiplier-model", None, None, "proxy", 1_400, [700, 0, 0, 0], 200, "0", "0"),
    ("empty-1", "claude", "no-usage-model", None, None, "proxy", 1_400, [0, 0, 0, 0], 200, "0", "1"),
    ("paid-1", "claude", "paid-model", None, None, "proxy", 1_400, [700, 0, 0, 0], 200, "0.42", "1"),
    // Priced through the candidates (exact after cleaning, prefix) but not backfilled yet.
    ("clean-1", "codex", "openrouter/gpt-5.5:free", None, None, "proxy", 1_500, [800, 0, 0, 0], 200, "0", "1"),
    ("prefix-1", "codex", "gpt-9-turbo", None, None, "proxy", 1_500, [800, 0, 0, 0], 200, "0", "1"),
    // A session row duplicating a proxy row is counted once.
    ("dup-proxy", "claude", "dup-model", None, None, "proxy", 2_000, [300, 30, 0, 0], 200, "0", "1"),
    ("dup-session", "claude", "Dup-Model", None, None, "session_log", 2_060, [300, 30, 0, 0], 200, "0", "1"),
    ("session-1", "claude", "session-model", None, None, "session_log", 2_100, [50, 5, 10, 20], 200, "0", "1"),
    // Spellings of the same normalized id merge; the busiest spelling names the row.
    ("case-1", "claude", "Case-Model", None, None, "proxy", 3_000, [100, 0, 0, 0], 200, "0", "1"),
    ("case-2", "gemini", "case-model", None, None, "proxy", 3_100, [400, 0, 0, 0], 200, "0", "1"),
    ("case-3", "claude", "vendor/case-model:beta", None, None, "proxy", 2_900, [50, 0, 0, 0], 200, "0", "1"),
];

fn seed() -> Result<Database, AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        insert_rows(&conn, ROWS)?;
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('gpt-9-turbo-preview', 'GPT 9 Turbo', '1', '2')",
            [],
        )?;
    }
    Ok(db)
}

#[test]
fn lists_models_used_without_pricing() -> Result<(), AppError> {
    let db = seed()?;

    assert_eq!(
        db.get_unpriced_models()?,
        vec![
            unpriced("x-pm", "x-pm", &["claude", "codex"], 2, 11_100, 1_100),
            unpriced("y-model", "y-model", &["claude"], 1, 2_000, 1_200),
            unpriced(
                "case-model",
                "case-model",
                &["claude", "gemini"],
                3,
                550,
                3_100
            ),
            unpriced("dup-model", "dup-model", &["claude"], 1, 330, 2_000),
            unpriced("session-model", "session-model", &["claude"], 1, 85, 2_100),
        ]
    );

    Ok(())
}

#[test]
fn a_saved_price_removes_the_model_and_backfills_its_rows() -> Result<(), AppError> {
    let db = seed()?;

    // The id the list offers is the one the lookup matches, even before the backfill runs.
    db.upsert_model_pricing("x-pm", "X PM", "1", "2", "0", "0")?;
    let models = db.get_unpriced_models()?;
    assert!(models.iter().all(|model| model.pricing_id != "x-pm"));
    assert_eq!(models.len(), 4);

    assert_eq!(db.backfill_missing_usage_costs_for_model("x-pm")?, 2);
    let conn = lock_conn!(db.conn);
    let cost: String = conn.query_row(
        "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = 'pm-1'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        rust_decimal::Decimal::from_str(&cost).unwrap(),
        rust_decimal::Decimal::from_str("0.011").unwrap()
    );

    Ok(())
}

#[test]
fn the_list_is_capped_at_the_busiest_models() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        for i in 0..(UNPRICED_MODELS_LIMIT as i64 + 5) {
            let request_id = format!("cap-{i}");
            let model = format!("cap-model-{i}");
            insert_rows(
                &conn,
                &[(
                    request_id.as_str(),
                    "claude",
                    model.as_str(),
                    None,
                    None,
                    "proxy",
                    1_000,
                    [100 + i, 0, 0, 0],
                    200,
                    "0",
                    "1",
                )],
            )?;
        }
    }

    let models = db.get_unpriced_models()?;
    assert_eq!(models.len(), UNPRICED_MODELS_LIMIT);
    assert_eq!(
        models[0].model,
        format!("cap-model-{}", UNPRICED_MODELS_LIMIT + 4)
    );
    assert!(models.iter().all(|model| model.model != "cap-model-0"));

    Ok(())
}

#[test]
fn pricing_basis_matches_the_backfill_lookup() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    conn.execute(
        "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
         VALUES ('custom-priced-model', 'Custom', '0.6', '2.5')",
        [],
    )?;

    let cases = [
        (Some("gpt-5.5"), "custom-priced-model", None),
        (Some("kimi-k2-novel"), "gpt-5.5", Some("gpt-5.5")),
        (Some(""), "gpt-5.5", None),
        (Some("unknown"), "custom-priced-model", None),
        (None, "gpt-5.5", Some("custom-priced-model")),
        (None, "takeover-real-model", Some("gpt-5.5")),
        (None, "unknown", Some("gpt-5.5")),
        (Some("null"), "", Some("custom-priced-model")),
        (None, "unknown", None),
        (None, "unknown", Some("unknown")),
        (None, "x/unknown", Some("gpt-5.5")),
    ];

    let mut cache = PricingCache::new();
    for (pricing_model, model, request_model) in cases {
        let resolved =
            Database::resolve_log_pricing(&conn, &mut cache, pricing_model, model, request_model)?
                .map(|pricing| pricing.input);
        let via_basis = match log_pricing_basis(pricing_model, model, request_model) {
            Some(basis) => Database::get_model_pricing_cached(&conn, &mut cache, basis)?
                .map(|pricing| pricing.input),
            None => None,
        };
        assert_eq!(
            via_basis, resolved,
            "pricing_model={pricing_model:?} model={model:?} request_model={request_model:?}"
        );
    }

    Ok(())
}
