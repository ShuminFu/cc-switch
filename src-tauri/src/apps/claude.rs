//! Claude Code.

use serde_json::Value;

use super::{SessionHooks, 
    first_non_empty, home, skills_dir_with_override, str_at, ApiFamily, AppEntry, AppType,
    ProxyProfile, TerminalEnv,
    DoctorProfile,
};
use crate::services::app_registry::{LivePaths, McpProjection};
use crate::services::provider::live::registry::ClaudeApp;
use crate::services::proxy::apps::ClaudeLive;
use crate::services::stream_check::StreamCheckService;
use crate::tray::TrayAppSection;

static TRAY: TrayAppSection = TrayAppSection {
    app_type: AppType::Claude,
    prefix: "claude_",
    empty_id: "claude_empty",
    header_label: "Claude",
    log_name: "Claude",
};

pub(crate) static ENTRY: AppEntry = AppEntry {
    app: AppType::Claude,
    id: "claude",
    display_name: "Claude",
    parse_aliases: &[],
    visible_by_default: true,
    legacy_snippet: true,
    legacy_common_config_usage: true,
    syncs_common_config_from_live: true,
    live: &ClaudeApp,
    takeover: Some(&ClaudeLive),
    additive: None,
    mcp: Some(McpProjection {
        sync_server: crate::mcp::sync_single_server_to_claude,
        remove_server: crate::mcp::remove_server_from_claude,
        import: crate::mcp::import_from_claude,
        apply_batch: Some(crate::mcp::apply_servers_to_claude),
    }),
    skills: true,
    syncs_skill_files: true,
    prompt_file: Some(|| {
        Ok(crate::prompt_files::get_base_dir_with_fallback(
            crate::config::get_claude_settings_path(),
            ".claude",
        )?
        .join("CLAUDE.md"))
    }),
    paths: || {
        Ok(LivePaths {
            dir: crate::config::get_claude_config_dir(),
            files: vec![crate::config::get_claude_settings_path()],
        })
    },
    skills_dir: || {
        skills_dir_with_override(
            crate::settings::get_claude_override_dir(),
            home().join(".claude").join("skills"),
        )
    },
    base_url: |p| StreamCheckService::adapter_base_url(&AppType::Claude, p),
    usage_credentials: anthropic_env_credentials,
    proxy: ProxyProfile::new(ApiFamily::Anthropic),
    deeplink_settings: crate::deeplink::provider::build_claude_settings,
    deeplink_meta: None,
    terminal_env: TerminalEnv {
        base_url_env: Some("ANTHROPIC_BASE_URL"),
        key_field: None,
    },
    tray: Some(&TRAY),
    doctor: DoctorProfile {
        extra_json_files: &[("liveConfig.claudeMcp", crate::config::get_claude_mcp_path)],
        ..DoctorProfile::DEFAULT
    },
    sessions: Some(SessionHooks {
        scan: crate::session_manager::providers::claude::scan_sessions,
        roots: || vec![crate::config::get_claude_config_dir().join("projects")],
        load_messages: crate::session_manager::providers::claude::load_messages,
        delete: crate::session_manager::providers::claude::delete_session,
        sqlite: None,
    }),
    subscription_quota: Some(crate::services::subscription::claude_quota),
    env_conflict_keywords: &["ANTHROPIC"],
    deeplink_merge: Some(crate::deeplink::provider::merge_claude_config),
};

/// Claude and Claude Desktop both use the Anthropic-style env map, keeping
/// the OpenRouter/Google key fallbacks the JS-script path relies on.
pub(crate) fn anthropic_env_credentials(settings: &Value) -> (String, String) {
    let env = settings.get("env");
    let base_url = str_at(env.and_then(|e| e.get("ANTHROPIC_BASE_URL")));
    let api_key = first_non_empty(
        env,
        &[
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "GOOGLE_API_KEY",
        ],
    );
    (base_url, api_key)
}
