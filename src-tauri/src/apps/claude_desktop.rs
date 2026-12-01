//! Claude Desktop (third-party provider profiles).

use super::{home, skills_dir_with_override, ApiFamily, AppEntry, AppType, ProxyProfile, TerminalEnv, DoctorProfile};
use crate::provider::{ClaudeDesktopMode, ProviderMeta};
use crate::services::app_registry::LivePaths;
use crate::services::provider::live::registry::ClaudeDesktopApp;
use crate::services::stream_check::StreamCheckService;

pub(crate) static ENTRY: AppEntry = AppEntry {
    app: AppType::ClaudeDesktop,
    id: "claude-desktop",
    display_name: "Claude Desktop",
    parse_aliases: &[],
    visible_by_default: true,
    legacy_snippet: false,
    legacy_common_config_usage: false,
    syncs_common_config_from_live: false,
    live: &ClaudeDesktopApp,
    takeover: None,
    additive: None,
    mcp: None,
    skills: false,
    // Claude Desktop 3P profiles don't use CC Switch skill sync.
    syncs_skill_files: false,
    prompt_file: None,
    paths: || {
        let dir = crate::claude_desktop_config::get_config_library_path()?;
        Ok(LivePaths {
            files: vec![dir.clone()],
            dir,
        })
    },
    skills_dir: || skills_dir_with_override(None, home().join(".claude-desktop").join("skills")),
    base_url: StreamCheckService::claude_desktop_base_url,
    usage_credentials: super::claude::anthropic_env_credentials,
    proxy: ProxyProfile {
        // Desktop-visible claude-* routes must map to the real upstream model;
        // unknown routes are an error rather than a default-model fallback.
        map_request_model: Some(crate::claude_desktop_config::map_proxy_request_model),
        // No global pricing defaults of its own: Claude's apply.
        pricing_defaults_from: Some("claude"),
        ..ProxyProfile::new(ApiFamily::Anthropic)
    },
    deeplink_settings: crate::deeplink::provider::build_claude_settings,
    deeplink_meta: Some(direct_mode),
    terminal_env: TerminalEnv {
        base_url_env: Some("ANTHROPIC_BASE_URL"),
        key_field: None,
    },
    tray: None,
    doctor: DoctorProfile::DEFAULT,
    sessions: None,
    subscription_quota: None,
    env_conflict_keywords: &[],
    deeplink_merge: None,
};

/// Deep-link imported Claude Desktop providers start in direct mode.
fn direct_mode(meta: &mut Option<ProviderMeta>) {
    meta.get_or_insert_with(ProviderMeta::default)
        .claude_desktop_mode = Some(ClaudeDesktopMode::Direct);
}
