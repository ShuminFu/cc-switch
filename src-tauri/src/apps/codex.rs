//! Codex CLI.

use serde_json::Value;

use super::{SessionHooks, home, skills_dir_with_override, ApiFamily, AppEntry, AppType, ProxyProfile, TerminalEnv, DoctorProfile};
use crate::services::app_registry::{LivePaths, McpProjection};
use crate::services::provider::live::registry::CodexApp;
use crate::services::proxy::apps::CodexLive;
use crate::services::stream_check::StreamCheckService;
use crate::tray::TrayAppSection;

static TRAY: TrayAppSection = TrayAppSection {
    app_type: AppType::Codex,
    prefix: "codex_",
    empty_id: "codex_empty",
    header_label: "Codex",
    log_name: "Codex",
};

pub(crate) static ENTRY: AppEntry = AppEntry {
    app: AppType::Codex,
    id: "codex",
    display_name: "Codex",
    parse_aliases: &[],
    visible_by_default: true,
    legacy_snippet: true,
    legacy_common_config_usage: true,
    syncs_common_config_from_live: true,
    live: &CodexApp,
    takeover: Some(&CodexLive),
    additive: None,
    mcp: Some(McpProjection {
        sync_server: crate::mcp::sync_single_server_to_codex,
        remove_server: crate::mcp::remove_server_from_codex,
        import: crate::mcp::import_from_codex,
        apply_batch: None,
    }),
    skills: true,
    syncs_skill_files: true,
    prompt_file: Some(|| {
        Ok(crate::prompt_files::get_base_dir_with_fallback(
            crate::codex_config::get_codex_auth_path(),
            ".codex",
        )?
        .join("AGENTS.md"))
    }),
    paths: || {
        Ok(LivePaths {
            dir: crate::codex_config::get_codex_config_dir(),
            files: vec![
                crate::codex_config::get_codex_auth_path(),
                crate::codex_config::get_codex_config_path(),
            ],
        })
    },
    skills_dir: || {
        skills_dir_with_override(
            crate::settings::get_codex_override_dir(),
            home().join(".codex").join("skills"),
        )
    },
    base_url: |p| StreamCheckService::adapter_base_url(&AppType::Codex, p),
    usage_credentials,
    proxy: ProxyProfile {
        codex_responses: true,
        official_auth_passthrough: true,
        input_includes_cache_read: true,
        session_logs_omit_cache_creation: true,
        ..ProxyProfile::new(ApiFamily::OpenAi)
    },
    deeplink_settings: crate::deeplink::provider::build_codex_settings,
    deeplink_meta: None,
    terminal_env: TerminalEnv {
        base_url_env: None,
        key_field: Some(("auth", "OPENAI_API_KEY")),
    },
    tray: Some(&TRAY),
    doctor: DoctorProfile {
        file_id_suffixes: &[("auth.json", "Auth")],
        ..DoctorProfile::DEFAULT
    },
    sessions: Some(SessionHooks {
        scan: crate::session_manager::providers::codex::scan_sessions,
        roots: crate::session_manager::providers::codex::session_roots,
        load_messages: crate::session_manager::providers::codex::load_messages,
        delete: crate::session_manager::providers::codex::delete_session,
        sqlite: None,
    }),
    subscription_quota: Some(crate::services::subscription::codex_quota),
    env_conflict_keywords: &["OPENAI"],
    deeplink_merge: Some(crate::deeplink::provider::merge_codex_config),
};

/// Codex keeps its key in `auth.OPENAI_API_KEY` and its base URL inside a
/// TOML `config` string, not in an `env` map.
fn usage_credentials(settings: &Value) -> (String, String) {
    let auth = settings.get("auth");
    let config_text = settings.get("config").and_then(|v| v.as_str());
    let api_key = crate::codex_config::extract_codex_api_key(auth, config_text).unwrap_or_default();
    let base_url = config_text
        .and_then(crate::codex_config::extract_codex_base_url)
        .unwrap_or_default();
    (base_url, api_key)
}
