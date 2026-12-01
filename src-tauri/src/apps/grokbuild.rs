//! Grok Build.

use serde_json::Value;

use super::{SessionHooks, home, skills_dir_with_override, ApiFamily, AppEntry, AppType, ProxyProfile, TerminalEnv, DoctorProfile};
use crate::services::app_registry::{LivePaths, McpProjection};
use crate::services::provider::live::registry::GrokApp;
use crate::services::proxy::apps::GrokLive;
use crate::services::stream_check::StreamCheckService;
use crate::tray::TrayAppSection;

static TRAY: TrayAppSection = TrayAppSection {
    app_type: AppType::GrokBuild,
    prefix: "grokbuild_",
    empty_id: "grokbuild_empty",
    header_label: "Grok Build",
    log_name: "Grok Build",
};

pub(crate) static ENTRY: AppEntry = AppEntry {
    app: AppType::GrokBuild,
    id: "grokbuild",
    display_name: "Grok Build",
    parse_aliases: &["grok-build", "grok_build", "grok"],
    visible_by_default: true,
    legacy_snippet: false,
    legacy_common_config_usage: false,
    syncs_common_config_from_live: false,
    live: &GrokApp,
    takeover: Some(&GrokLive),
    additive: None,
    mcp: Some(McpProjection {
        sync_server: crate::mcp::sync_single_server_to_grokbuild,
        remove_server: crate::mcp::remove_server_from_grokbuild,
        import: crate::mcp::import_from_grokbuild,
        apply_batch: None,
    }),
    skills: true,
    syncs_skill_files: true,
    prompt_file: Some(|| Ok(crate::grok_config::get_grok_config_dir().join("AGENTS.md"))),
    paths: || {
        Ok(LivePaths {
            dir: crate::grok_config::get_grok_config_dir(),
            files: vec![crate::grok_config::get_grok_config_path()],
        })
    },
    skills_dir: || {
        skills_dir_with_override(
            crate::settings::get_grok_override_dir(),
            home().join(".grok").join("skills"),
        )
    },
    base_url: |p| StreamCheckService::adapter_base_url(&AppType::GrokBuild, p),
    usage_credentials,
    proxy: ProxyProfile {
        codex_responses: true,
        // Grok Build exposes a stable client-side model profile in config.toml.
        pins_upstream_model: true,
        input_includes_cache_read: true,
        ..ProxyProfile::new(ApiFamily::OpenAi)
    },
    deeplink_settings: crate::deeplink::provider::build_grokbuild_settings,
    deeplink_meta: None,
    terminal_env: TerminalEnv::NONE,
    tray: Some(&TRAY),
    doctor: DoctorProfile::DEFAULT,
    sessions: Some(SessionHooks {
        scan: crate::session_manager::providers::grokbuild::scan_sessions,
        roots: crate::session_manager::providers::grokbuild::session_roots,
        load_messages: crate::session_manager::providers::grokbuild::load_messages,
        delete: crate::session_manager::providers::grokbuild::delete_session,
        sqlite: None,
    }),
    subscription_quota: None,
    env_conflict_keywords: &[],
    deeplink_merge: Some(crate::deeplink::provider::merge_grokbuild_config),
};

fn usage_credentials(settings: &Value) -> (String, String) {
    settings
        .get("config")
        .and_then(Value::as_str)
        .and_then(crate::grok_config::extract_credentials)
        .unwrap_or_default()
}
