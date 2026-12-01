use super::{format_script_summary, format_subscription_summary, TRAY_ID, TRAY_SECTIONS};
use crate::app_config::AppType;
use crate::provider::{UsageData, UsageResult};
use crate::services::subscription::{
    CredentialStatus, QuotaTier, SubscriptionQuota, TIER_FIVE_HOUR, TIER_GEMINI_FLASH,
    TIER_GEMINI_FLASH_LITE, TIER_GEMINI_PRO, TIER_MONTHLY, TIER_SEVEN_DAY, TIER_SEVEN_DAY_OPUS,
    TIER_SEVEN_DAY_SONNET, TIER_THIRTY_DAY, TIER_WEEKLY_LIMIT,
};

#[test]
fn tray_texts_fall_back_to_english_for_other_ui_languages() {
    assert_eq!(
        super::TrayTexts::from_language("de").show_main,
        super::TrayTexts::from_language("en").show_main
    );
    assert_ne!(
        super::TrayTexts::from_language("zh").show_main,
        super::TrayTexts::from_language("en").show_main
    );
}

#[test]
fn tray_id_is_unique_to_app() {
    assert_eq!(TRAY_ID, "cc-switch");
    assert_ne!(TRAY_ID, "main");
}

#[test]
fn locale_maps_traditional_chinese_variants_to_zh_tw() {
    use super::map_locale_to_tray_language;
    for locale in [
        "zh-TW",
        "zh-HK",
        "zh-MO",
        "zh-Hant",
        "zh-Hant-TW",
        "zh-hant-hk",
    ] {
        assert_eq!(
            map_locale_to_tray_language(locale),
            "zh-TW",
            "expected {locale} -> zh-TW"
        );
    }
}

#[test]
fn locale_maps_simplified_chinese_variants_to_zh() {
    use super::map_locale_to_tray_language;
    for locale in ["zh", "zh-CN", "zh-SG", "zh-Hans", "zh-Hans-CN"] {
        assert_eq!(
            map_locale_to_tray_language(locale),
            "zh",
            "expected {locale} -> zh"
        );
    }
}

#[test]
fn locale_maps_japanese_and_english() {
    use super::map_locale_to_tray_language;
    assert_eq!(map_locale_to_tray_language("ja-JP"), "ja");
    assert_eq!(map_locale_to_tray_language("ja"), "ja");
    assert_eq!(map_locale_to_tray_language("en-US"), "en");
    assert_eq!(map_locale_to_tray_language("en"), "en");
}

#[test]
fn locale_unknown_falls_back_to_zh() {
    use super::map_locale_to_tray_language;
    // 与前端 getInitialLanguage 的默认值保持一致。
    for locale in ["de-DE", "fr", "ko-KR", ""] {
        assert_eq!(
            map_locale_to_tray_language(locale),
            "zh",
            "expected {locale} -> zh (default)"
        );
    }
}

#[test]
fn tray_sections_include_grokbuild_provider_switching() {
    let section = TRAY_SECTIONS
        .iter()
        .find(|section| section.app_type == AppType::GrokBuild)
        .expect("Grok Build tray section should exist");

    assert_eq!(section.prefix, "grokbuild_");
    assert_eq!(section.empty_id, "grokbuild_empty");
    assert_eq!(section.header_label, "Grok Build");
}

fn make_quota(tool: &str, success: bool, tiers: Vec<QuotaTier>) -> SubscriptionQuota {
    SubscriptionQuota {
        tool: tool.to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success,
        tiers,
        extra_usage: None,
        error: None,
        queried_at: Some(0),
    }
}

fn tier(name: &str, utilization: f64) -> QuotaTier {
    QuotaTier {
        name: name.to_string(),
        utilization,
        resets_at: None,
        used_value_usd: None,
        max_value_usd: None,
    }
}

#[test]
fn claude_summary_uses_h_and_w_labels() {
    let quota = make_quota(
        "claude",
        true,
        vec![tier("five_hour", 9.0), tier("seven_day", 27.0)],
    );
    let s = format_subscription_summary(&quota).expect("should format");
    assert!(s.contains("h9%"), "expected h9% in {s}");
    assert!(s.contains("w27%"), "expected w27% in {s}");
}

#[test]
fn gemini_summary_uses_p_and_f_labels() {
    let quota = make_quota(
        "gemini",
        true,
        vec![tier("gemini_pro", 15.0), tier("gemini_flash", 42.0)],
    );
    let s = format_subscription_summary(&quota).expect("should format");
    assert!(s.contains("p15%"), "expected p15% in {s}");
    assert!(s.contains("f42%"), "expected f42% in {s}");
}

#[test]
fn gemini_summary_includes_all_three_tiers() {
    let quota = make_quota(
        "gemini",
        true,
        vec![
            tier("gemini_pro", 5.0),
            tier("gemini_flash", 42.0),
            tier("gemini_flash_lite", 80.0),
        ],
    );
    let s = format_subscription_summary(&quota).expect("should format");
    assert!(s.contains("p5%"), "expected p5% in {s}");
    assert!(s.contains("f42%"), "expected f42% in {s}");
    assert!(s.contains("l80%"), "expected l80% in {s}");
}

#[test]
fn gemini_summary_lite_only_still_renders() {
    // flash_lite 如果是 API 返回的唯一 tier，仍应显示（避免前端 footer 能看到、
    // 托盘空白的不对称）。
    let quota = make_quota("gemini", true, vec![tier("gemini_flash_lite", 80.0)]);
    let s = format_subscription_summary(&quota).expect("should format");
    assert!(s.contains("l80%"), "expected l80% in {s}");
}

#[test]
fn codex_summary_thirty_day_only_still_renders() {
    // Codex 免费方案的唯一 tier 是 30 天窗口。前端 footer 已能显示（TIER_I18N_KEYS
    // 有 "30_day"），托盘也必须能显示——否则就是这条不变量要防的非对称：footer
    // 能看到、托盘却空白。30_day 归入 "m" 月分组。见 #3651。
    let quota = make_quota("codex", true, vec![tier(TIER_THIRTY_DAY, 85.0)]);
    let s = format_subscription_summary(&quota).expect("should format");
    assert!(s.contains("m85%"), "expected m85% in {s}");
}

#[test]
fn gemini_summary_emoji_reflects_highest_tier_including_lite() {
    // lite 是利用率最高的那条 → emoji 必须是红色，不能被 pro/flash 掩盖。
    let quota = make_quota(
        "gemini",
        true,
        vec![
            tier("gemini_pro", 10.0),
            tier("gemini_flash", 20.0),
            tier("gemini_flash_lite", 95.0),
        ],
    );
    let s = format_subscription_summary(&quota).unwrap();
    assert!(
        s.starts_with("\u{1F534}"),
        "expected red emoji (lite worst) in {s}"
    );
}

#[test]
fn worst_emoji_reflects_highest_utilization() {
    // 🔴 = \u{1F534}; 任一 tier ≥ 90% 时预期显示红色。
    let quota = make_quota(
        "claude",
        true,
        vec![tier("five_hour", 10.0), tier("seven_day", 95.0)],
    );
    let s = format_subscription_summary(&quota).unwrap();
    assert!(s.starts_with("\u{1F534}"), "expected red emoji in {s}");
}

#[test]
fn subscription_summary_week_aliases_use_highest_utilization() {
    let quota = make_quota(
        "claude",
        true,
        vec![
            tier(TIER_FIVE_HOUR, 10.0),
            tier(TIER_SEVEN_DAY_OPUS, 20.0),
            tier(TIER_SEVEN_DAY_SONNET, 95.0),
        ],
    );
    let s = format_subscription_summary(&quota).unwrap();
    assert!(s.contains("w95%"), "expected w95% in {s}");
    assert!(s.starts_with("\u{1F534}"), "expected red emoji in {s}");
}

#[test]
fn failure_quota_returns_none() {
    let quota = make_quota("claude", false, vec![tier("five_hour", 50.0)]);
    assert!(format_subscription_summary(&quota).is_none());
}

#[test]
fn unknown_tiers_return_none() {
    let quota = make_quota("claude", true, vec![tier("one_hour", 80.0)]);
    assert!(format_subscription_summary(&quota).is_none());
}

#[test]
fn gemini_without_any_known_tiers_returns_none() {
    // 完全没有 pro/flash/flash_lite 三种 tier 的退化响应 → None。
    let quota = make_quota("gemini", true, vec![tier("some_future_tier", 80.0)]);
    assert!(format_subscription_summary(&quota).is_none());
}

fn usage_data(plan_name: Option<&str>, utilization: f64) -> UsageData {
    UsageData {
        plan_name: plan_name.map(String::from),
        extra: None,
        is_valid: Some(true),
        invalid_message: None,
        total: Some(100.0),
        used: Some(utilization),
        remaining: Some(100.0 - utilization),
        unit: Some("%".to_string()),
    }
}

fn usage_result(success: bool, data: Vec<UsageData>) -> UsageResult {
    UsageResult {
        success,
        data: if data.is_empty() { None } else { Some(data) },
        error: None,
    }
}

#[test]
fn script_summary_token_plan_two_tiers() {
    let r = usage_result(
        true,
        vec![
            usage_data(Some(TIER_FIVE_HOUR), 12.0),
            usage_data(Some(TIER_WEEKLY_LIMIT), 80.0),
        ],
    );
    let s = format_script_summary(&r).expect("should format");
    assert!(s.contains("h12%"), "expected h12% in {s}");
    assert!(s.contains("w80%"), "expected w80% in {s}");
    assert!(s.starts_with("\u{1F7E0}"), "expected orange emoji in {s}");
}

#[test]
fn script_summary_token_plan_worst_drives_emoji() {
    let r = usage_result(
        true,
        vec![
            usage_data(Some(TIER_FIVE_HOUR), 20.0),
            usage_data(Some(TIER_WEEKLY_LIMIT), 95.0),
        ],
    );
    let s = format_script_summary(&r).unwrap();
    assert!(s.starts_with("\u{1F534}"), "expected red emoji in {s}");
}

#[test]
fn script_summary_token_plan_five_hour_only() {
    let r = usage_result(true, vec![usage_data(Some(TIER_FIVE_HOUR), 8.0)]);
    let s = format_script_summary(&r).expect("should format");
    assert!(s.contains("h8%"), "expected h8% in {s}");
    assert!(
        !s.contains("plan_name"),
        "plan_name should not leak into label: {s}"
    );
}

#[test]
fn script_summary_token_plan_weekly_only() {
    let r = usage_result(true, vec![usage_data(Some(TIER_WEEKLY_LIMIT), 50.0)]);
    let s = format_script_summary(&r).expect("should format");
    assert!(s.contains("w50%"), "expected w50% in {s}");
}

#[test]
fn script_summary_token_plan_volcengine_three_tiers_with_monthly() {
    // 火山方舟 Agent Plan 回 5h/周/月三档，托盘应包含 m（月）窗口，
    // 不再静默丢弃。
    let r = usage_result(
        true,
        vec![
            usage_data(Some(TIER_FIVE_HOUR), 25.0),
            usage_data(Some(TIER_WEEKLY_LIMIT), 30.0),
            usage_data(Some(TIER_MONTHLY), 42.0),
        ],
    );
    let s = format_script_summary(&r).expect("should format");
    assert!(s.contains("h25%"), "expected h25% in {s}");
    assert!(s.contains("w30%"), "expected w30% in {s}");
    assert!(s.contains("m42%"), "expected m42% in {s}");
}

#[test]
fn script_summary_token_plan_monthly_only_renders_label_not_raw_name() {
    // 仅月窗口激活时不应回落到原始 "monthly" 机器名，而是走 m 标签。
    let r = usage_result(true, vec![usage_data(Some(TIER_MONTHLY), 60.0)]);
    let s = format_script_summary(&r).expect("should format");
    assert!(s.contains("m60%"), "expected m60% in {s}");
    assert!(
        !s.contains("monthly"),
        "raw tier name should not leak into label: {s}"
    );
}

#[test]
fn script_summary_official_subscription_claude_uses_h_and_w_labels() {
    let r = usage_result(
        true,
        vec![
            usage_data(Some(TIER_FIVE_HOUR), 12.0),
            usage_data(Some(TIER_SEVEN_DAY), 80.0),
        ],
    );
    let s = format_script_summary(&r).expect("should format");
    assert!(s.contains("h12%"), "expected h12% in {s}");
    assert!(s.contains("w80%"), "expected w80% in {s}");
    assert!(
        !s.contains(TIER_SEVEN_DAY),
        "tier machine name should not leak into label: {s}"
    );
}

#[test]
fn script_summary_week_aliases_use_highest_utilization() {
    let r = usage_result(
        true,
        vec![
            usage_data(Some(TIER_FIVE_HOUR), 10.0),
            usage_data(Some(TIER_SEVEN_DAY_OPUS), 20.0),
            usage_data(Some(TIER_SEVEN_DAY_SONNET), 95.0),
        ],
    );
    let s = format_script_summary(&r).unwrap();
    assert!(s.contains("w95%"), "expected w95% in {s}");
    assert!(s.starts_with("\u{1F534}"), "expected red emoji in {s}");
}

#[test]
fn script_summary_official_subscription_gemini_uses_short_labels() {
    let r = usage_result(
        true,
        vec![
            usage_data(Some(TIER_GEMINI_PRO), 15.0),
            usage_data(Some(TIER_GEMINI_FLASH), 42.0),
            usage_data(Some(TIER_GEMINI_FLASH_LITE), 80.0),
        ],
    );
    let s = format_script_summary(&r).expect("should format");
    assert!(s.contains("p15%"), "expected p15% in {s}");
    assert!(s.contains("f42%"), "expected f42% in {s}");
    assert!(s.contains("l80%"), "expected l80% in {s}");
    assert!(
        !s.contains("gemini_"),
        "Gemini tier machine names should not leak into label: {s}"
    );
}

#[test]
fn script_summary_single_bucket_fallback_with_plan_name() {
    let r = usage_result(true, vec![usage_data(Some("Copilot Pro"), 40.0)]);
    let s = format_script_summary(&r).expect("should format");
    assert!(s.contains("Copilot Pro"), "expected plan name in {s}");
    assert!(s.contains("40%"), "expected 40% in {s}");
    assert!(
        !s.contains("h40%"),
        "must not relabel non-token-plan data as h: {s}"
    );
}

#[test]
fn script_summary_single_bucket_fallback_without_plan_name() {
    let r = usage_result(true, vec![usage_data(None, 15.0)]);
    let s = format_script_summary(&r).expect("should format");
    assert_eq!(s, "\u{1F7E2} 15%", "expected emoji + pct only, got {s}");
}

#[test]
fn script_summary_failure_returns_none() {
    let r = usage_result(false, vec![usage_data(Some(TIER_FIVE_HOUR), 12.0)]);
    assert!(format_script_summary(&r).is_none());
}

#[test]
fn script_summary_empty_data_returns_none() {
    let r = usage_result(true, vec![]);
    assert!(format_script_summary(&r).is_none());
}

// ---- CCS-524 -----------------------------------------------------------

#[test]
#[serial_test::serial]
fn failed_tray_switch_restores_failover_flags() {
    use crate::database::Database;
    use crate::store::AppState;
    use std::sync::Arc;

    let home = tempfile::tempdir().expect("tempdir");
    let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());

    let state = AppState::new(Arc::new(Database::memory().expect("memory db")));
    let app = AppType::Claude;
    state
        .db
        .set_proxy_flags_sync(app.as_str(), true, true)
        .expect("seed flags");
    assert_eq!(state.db.get_proxy_flags_sync(app.as_str()), (true, true));

    let err = super::switch_provider_from_tray(
        &state,
        &app,
        "does-not-exist",
        crate::services::switch_history::SwitchSource::Tray,
    )
    .expect_err("switching to a missing provider fails");
    assert!(err.to_string().contains("does-not-exist"), "{err}");
    assert_eq!(
        state.db.get_proxy_flags_sync(app.as_str()),
        (true, true),
        "auto-failover must be restored after a failed tray switch"
    );

    match old_home {
        Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
}

/// CCS-1404: a tray menu event, dispatched in a mock Tauri runtime, switches
/// the provider through the pipeline (database, history with source Tray,
/// one post-switch hook run, which rebuilds the tray); a click on a missing
/// provider reports the failure and restores the failover flags.
#[test]
#[serial_test::serial]
fn tray_menu_event_switches_the_provider_in_a_mock_runtime() {
    use crate::services::provider::pipeline_tests::{state_with_claude, TestHome};
    use crate::services::provider::post_switch::observed;
    use crate::services::switch_history::{SwitchHistory, SwitchSource};
    use tauri::{Listener, Manager};

    let _home = TestHome::new();
    let state = state_with_claude(&["a", "b"]);
    state.db.set_current_provider("claude", "a").unwrap();
    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    app.manage(state.shared_handle());
    let handle = app.handle().clone();
    let failures = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    {
        let failures = failures.clone();
        handle.listen("tray-switch-failed", move |event| {
            failures.lock().unwrap().push(event.payload().to_string());
        });
    }

    let wait_for = |done: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !done() {
            assert!(std::time::Instant::now() < deadline, "timed out");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };

    observed::take();
    assert!(super::handle_provider_tray_event(&handle, "claude_b"));
    wait_for(&|| !observed::peek().is_empty());
    assert_eq!(
        state.db.get_current_provider("claude").unwrap().as_deref(),
        Some("b")
    );
    let entry = SwitchHistory::default_store().list(Some("claude"))[0].clone();
    assert_eq!(entry.source, Some(SwitchSource::Tray));
    assert_eq!(entry.to_id.as_deref(), Some("b"));
    let effects = observed::take();
    assert_eq!(effects.len(), 1, "one hook run: event + tray rebuild");
    assert_eq!(effects[0].source, SwitchSource::Tray);
    assert!(effects[0].recent_recorded);

    // A failing click: error event, failover flags restored, no switch.
    state.db.set_proxy_flags_sync("claude", true, true).unwrap();
    assert!(super::handle_provider_tray_event(&handle, "claude_missing"));
    wait_for(&|| !failures.lock().unwrap().is_empty());
    assert!(failures.lock().unwrap()[0].contains("missing"));
    assert_eq!(state.db.get_proxy_flags_sync("claude"), (true, true));
    assert_eq!(
        state.db.get_current_provider("claude").unwrap().as_deref(),
        Some("b")
    );
    assert!(observed::take().is_empty());
}
