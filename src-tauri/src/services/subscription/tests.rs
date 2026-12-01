use super::*;

#[test]
fn window_seconds_map_to_expected_tier_names() {
    // 官方特例窗口
    assert_eq!(window_seconds_to_tier_name(18000), TIER_FIVE_HOUR);
    assert_eq!(window_seconds_to_tier_name(604800), TIER_SEVEN_DAY);
    // Codex 免费方案的次要窗口是 30 天（30 * 24 * 3600 = 2_592_000 秒）。
    // 前端 TIER_I18N_KEYS 与 tray 月分组都需要认得 "30_day"，见 #3651。
    assert_eq!(window_seconds_to_tier_name(2_592_000), TIER_THIRTY_DAY);
    // 其他窗口按小时/天回退命名
    assert_eq!(window_seconds_to_tier_name(3600), "1_hour");
    assert_eq!(window_seconds_to_tier_name(86400), "1_day");
    assert_eq!(window_seconds_to_tier_name(7 * 3600), "7_hour");
    assert_eq!(window_seconds_to_tier_name(3 * 86400 + 100), "3_day");
}

const FAR_FUTURE_MS: i64 = 4_102_444_800_000; // 2100-01-01
const PAST_MS: i64 = 1_500_000_000_000; // 2017-07-14 (above the 1e12 millis threshold)

#[test]
fn claude_credentials_valid_with_either_key_name() {
    for key in ["claudeAiOauth", "claude.ai_oauth"] {
        let content = serde_json::json!({
            key: {"accessToken": "tok", "expiresAt": FAR_FUTURE_MS}
        })
        .to_string();
        let (token, status, message) = parse_claude_credentials_json(&content);
        assert_eq!(token.as_deref(), Some("tok"), "{key}");
        assert!(matches!(status, CredentialStatus::Valid), "{key}");
        assert!(message.is_none());
    }
    // No expiry at all → valid.
    let (_, status, _) =
        parse_claude_credentials_json(r#"{"claudeAiOauth":{"accessToken":"tok"}}"#);
    assert!(matches!(status, CredentialStatus::Valid));
}

#[test]
fn claude_credentials_expired_keeps_token() {
    let content = format!(r#"{{"claudeAiOauth":{{"accessToken":"tok","expiresAt":{PAST_MS}}}}}"#);
    let (token, status, message) = parse_claude_credentials_json(&content);
    assert_eq!(token.as_deref(), Some("tok"));
    assert!(matches!(status, CredentialStatus::Expired));
    assert_eq!(message.as_deref(), Some("OAuth token has expired"));
}

#[test]
fn claude_credentials_failure_paths() {
    let cases = [
        ("not json", "Failed to parse credentials JSON"),
        ("{}", "No OAuth entry found in credentials"),
        (r#"{"claudeAiOauth":"str"}"#, "Failed to parse OAuth entry"),
        (r#"{"claudeAiOauth":{}}"#, "accessToken is empty or missing"),
        (
            r#"{"claudeAiOauth":{"accessToken":""}}"#,
            "accessToken is empty or missing",
        ),
    ];
    for (content, expected) in cases {
        let (token, status, message) = parse_claude_credentials_json(content);
        assert!(token.is_none(), "{content}");
        assert!(matches!(status, CredentialStatus::ParseError), "{content}");
        assert!(message.unwrap().starts_with(expected), "{content}");
    }
}

#[test]
fn token_expiry_accepts_seconds_millis_and_iso_strings() {
    use serde_json::json;
    assert!(is_token_expired(&json!(1_000_000_000))); // seconds, 2001
    assert!(is_token_expired(&json!(PAST_MS))); // millis, 2017
    assert!(!is_token_expired(&json!(FAR_FUTURE_MS)));
    assert!(!is_token_expired(&json!(4_102_444_800_u64))); // seconds, 2100
    assert!(is_token_expired(&json!("2001-01-01T00:00:00Z")));
    assert!(!is_token_expired(&json!("2100-01-01T00:00:00+00:00")));
    assert!(is_token_expired(&json!("2001-01-01T00:00:00.000")));
    // Unparseable / other types are never treated as expired.
    assert!(!is_token_expired(&json!("tomorrow")));
    assert!(!is_token_expired(&json!(-5)));
    assert!(!is_token_expired(&json!(null)));
}

#[test]
fn codex_credentials_paths() {
    let valid = parse_codex_credentials_json(
        r#"{"auth_mode":"chatgpt","tokens":{"access_token":"at","account_id":"acc"},"last_refresh":"2100-01-01T00:00:00Z"}"#,
    );
    assert_eq!(valid.0.as_deref(), Some("at"));
    assert_eq!(valid.1.as_deref(), Some("acc"));
    assert!(matches!(valid.2, CredentialStatus::Valid));

    let stale = parse_codex_credentials_json(
        r#"{"auth_mode":"chatgpt","tokens":{"access_token":"at"},"last_refresh":"2001-01-01T00:00:00Z"}"#,
    );
    assert_eq!(stale.0.as_deref(), Some("at"));
    assert!(matches!(stale.2, CredentialStatus::Expired));

    let api_key_mode = parse_codex_credentials_json(r#"{"auth_mode":"apikey"}"#);
    assert!(matches!(api_key_mode.2, CredentialStatus::NotFound));
    assert_eq!(
        api_key_mode.3.as_deref(),
        Some("Codex not using OAuth mode")
    );

    for (content, expected) in [
        ("{", "Failed to parse Codex auth JSON"),
        (r#"{"auth_mode":"chatgpt"}"#, "No tokens in Codex auth"),
        (
            r#"{"auth_mode":"chatgpt","tokens":{"access_token":""}}"#,
            "access_token is empty or missing",
        ),
    ] {
        let (token, _, status, message) = parse_codex_credentials_json(content);
        assert!(token.is_none(), "{content}");
        assert!(matches!(status, CredentialStatus::ParseError), "{content}");
        assert!(message.unwrap().starts_with(expected), "{content}");
    }
}

#[test]
fn codex_token_staleness_threshold_is_eight_days() {
    let fresh = (chrono::Utc::now() - chrono::Duration::days(7)).to_rfc3339();
    let old = (chrono::Utc::now() - chrono::Duration::days(9)).to_rfc3339();
    assert!(!is_codex_token_stale(&fresh));
    assert!(is_codex_token_stale(&old));
    assert!(!is_codex_token_stale("garbage"));
}

#[test]
fn gemini_file_credentials_paths() {
    let valid = parse_gemini_file_json(&format!(
        r#"{{"access_token":"at","refresh_token":"rt","expiry_date":{FAR_FUTURE_MS}}}"#
    ));
    assert_eq!(valid.0.as_deref(), Some("at"));
    assert_eq!(valid.1.as_deref(), Some("rt"));
    assert!(matches!(valid.2, CredentialStatus::Valid));

    let expired = parse_gemini_file_json(&format!(
        r#"{{"access_token":"at","refresh_token":"rt","expiry_date":{PAST_MS}}}"#
    ));
    assert!(matches!(expired.2, CredentialStatus::Expired));
    assert_eq!(expired.1.as_deref(), Some("rt"));

    let missing = parse_gemini_file_json(r#"{"refresh_token":"rt"}"#);
    assert!(missing.0.is_none());
    assert_eq!(missing.1.as_deref(), Some("rt"));
    assert!(matches!(missing.2, CredentialStatus::ParseError));

    let bad = parse_gemini_file_json("[");
    assert!(matches!(bad.2, CredentialStatus::ParseError));
}

#[test]
fn gemini_keychain_credentials_nested_and_flat() {
    let nested = parse_gemini_keychain_json(&format!(
        r#"{{"token":{{"accessToken":"at","refreshToken":"rt","expiresAt":{FAR_FUTURE_MS}}}}}"#
    ));
    assert_eq!(nested.0.as_deref(), Some("at"));
    assert!(matches!(nested.2, CredentialStatus::Valid));

    let expired = parse_gemini_keychain_json(&format!(
        r#"{{"token":{{"accessToken":"at","expiresAt":{PAST_MS}}}}}"#
    ));
    assert!(matches!(expired.2, CredentialStatus::Expired));

    let empty = parse_gemini_keychain_json(r#"{"token":{"accessToken":"","refreshToken":"rt"}}"#);
    assert!(empty.0.is_none());
    assert_eq!(empty.1.as_deref(), Some("rt"));
    assert!(matches!(empty.2, CredentialStatus::ParseError));

    // Flat (file-format) payload in the keychain falls back to the file parser.
    let flat = parse_gemini_keychain_json(r#"{"access_token":"flat"}"#);
    assert_eq!(flat.0.as_deref(), Some("flat"));
    assert!(matches!(flat.2, CredentialStatus::Valid));

    assert!(matches!(
        parse_gemini_keychain_json("nope").2,
        CredentialStatus::ParseError
    ));
}

#[test]
fn gemini_project_id_and_model_classification() {
    use serde_json::json;
    assert_eq!(extract_project_id(&json!("p-1")).as_deref(), Some("p-1"));
    assert_eq!(
        extract_project_id(&json!({"id": "p-2", "projectId": "x"})).as_deref(),
        Some("p-2")
    );
    assert_eq!(
        extract_project_id(&json!({"projectId": "p-3"})).as_deref(),
        Some("p-3")
    );
    assert_eq!(extract_project_id(&json!({"other": 1})), None);
    assert_eq!(extract_project_id(&json!(42)), None);

    assert_eq!(
        classify_gemini_model("gemini-2.5-flash-lite"),
        TIER_GEMINI_FLASH_LITE
    );
    assert_eq!(classify_gemini_model("gemini-2.5-flash"), TIER_GEMINI_FLASH);
    assert_eq!(classify_gemini_model("gemini-2.5-pro"), TIER_GEMINI_PRO);
    assert_eq!(classify_gemini_model("gemma-3"), "gemma-3");
}

#[test]
fn unix_timestamps_render_as_rfc3339() {
    assert_eq!(
        unix_ts_to_iso(0).as_deref(),
        Some("1970-01-01T00:00:00+00:00")
    );
    assert_eq!(unix_ts_to_iso(i64::MAX), None);
}

/// REF-21: the quota query is a registry hook; unknown tools and apps
/// without one report "not found" without touching credentials.
#[tokio::test]
async fn quota_queries_come_from_the_registry() {
    let with_quota: Vec<&str> = AppType::all()
        .filter(|app| app.entry().subscription_quota.is_some())
        .map(|app| app.entry().id)
        .collect();
    assert_eq!(with_quota, ["claude", "codex", "gemini"]);
    for tool in ["opencode", "claude-desktop", "unknown"] {
        let quota = get_subscription_quota(tool).await.expect("not found is Ok");
        assert!(
            matches!(quota.credential_status, CredentialStatus::NotFound),
            "{tool}"
        );
        assert_eq!(quota.tool, tool);
    }
}
