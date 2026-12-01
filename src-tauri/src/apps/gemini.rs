//! Gemini CLI.

use serde_json::Value;

use super::{SessionHooks, 
    first_non_empty, home, skills_dir_with_override, str_at, ApiFamily, AppEntry, AppType,
    ProxyProfile, TerminalEnv,
    DoctorProfile,
};
use crate::services::app_registry::{LivePaths, McpProjection};
use crate::services::provider::live::registry::GeminiApp;
use crate::services::proxy::apps::GeminiLive;
use crate::services::stream_check::StreamCheckService;
use crate::tray::TrayAppSection;

static TRAY: TrayAppSection = TrayAppSection {
    app_type: AppType::Gemini,
    prefix: "gemini_",
    empty_id: "gemini_empty",
    header_label: "Gemini",
    log_name: "Gemini",
};

pub(crate) static ENTRY: AppEntry = AppEntry {
    app: AppType::Gemini,
    id: "gemini",
    display_name: "Gemini",
    parse_aliases: &[],
    visible_by_default: true,
    legacy_snippet: true,
    legacy_common_config_usage: true,
    syncs_common_config_from_live: false,
    live: &GeminiApp,
    takeover: Some(&GeminiLive),
    additive: None,
    mcp: Some(McpProjection {
        sync_server: crate::mcp::sync_single_server_to_gemini,
        remove_server: crate::mcp::remove_server_from_gemini,
        import: crate::mcp::import_from_gemini,
        apply_batch: None,
    }),
    skills: true,
    syncs_skill_files: true,
    prompt_file: Some(|| Ok(crate::gemini_config::get_gemini_dir().join("GEMINI.md"))),
    paths: || {
        Ok(LivePaths {
            dir: crate::gemini_config::get_gemini_dir(),
            files: vec![
                crate::gemini_config::get_gemini_env_path(),
                crate::gemini_config::get_gemini_settings_path(),
            ],
        })
    },
    skills_dir: || {
        skills_dir_with_override(
            crate::settings::get_gemini_override_dir(),
            home().join(".gemini").join("skills"),
        )
    },
    base_url: |p| StreamCheckService::adapter_base_url(&AppType::Gemini, p),
    usage_credentials,
    proxy: ProxyProfile {
        input_includes_cache_read: true,
        session_logs_omit_cache_creation: true,
        ..ProxyProfile::new(ApiFamily::Gemini)
    },
    deeplink_settings: crate::deeplink::provider::build_gemini_settings,
    deeplink_meta: None,
    terminal_env: TerminalEnv {
        base_url_env: Some("GOOGLE_GEMINI_BASE_URL"),
        key_field: Some(("api_key", "GEMINI_API_KEY")),
    },
    tray: Some(&TRAY),
    doctor: DoctorProfile {
        file_id_suffixes: &[(".env", "Env")],
        ..DoctorProfile::DEFAULT
    },
    sessions: Some(SessionHooks {
        scan: crate::session_manager::providers::gemini::scan_sessions,
        roots: || vec![crate::gemini_config::get_gemini_dir().join("tmp")],
        load_messages: crate::session_manager::providers::gemini::load_messages,
        delete: crate::session_manager::providers::gemini::delete_session,
        sqlite: None,
    }),
    subscription_quota: Some(crate::services::subscription::gemini_quota),
    env_conflict_keywords: &["GEMINI", "GOOGLE_GEMINI"],
    deeplink_merge: Some(crate::deeplink::provider::merge_gemini_config),
};

/// Gemini uses Google-specific env keys (with a legacy GOOGLE_API_KEY fallback).
fn usage_credentials(settings: &Value) -> (String, String) {
    let env = settings.get("env");
    let base_url = str_at(env.and_then(|e| e.get("GOOGLE_GEMINI_BASE_URL")));
    let api_key = first_non_empty(env, &["GEMINI_API_KEY", "GOOGLE_API_KEY"]);
    (base_url, api_key)
}
