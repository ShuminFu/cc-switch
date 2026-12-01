//! OpenClaw (additive mode).

use serde_json::Value;

use super::{SessionHooks, home, skills_dir_with_override, str_at, ApiFamily, AppEntry, AppType, ProxyProfile, TerminalEnv, DoctorProfile};
use crate::services::app_registry::LivePaths;
use crate::services::provider::live::OpenClawLive;
use crate::services::stream_check::StreamCheckService;

pub(crate) static ENTRY: AppEntry = AppEntry {
    app: AppType::OpenClaw,
    id: "openclaw",
    display_name: "OpenClaw",
    parse_aliases: &[],
    visible_by_default: true,
    legacy_snippet: true,
    legacy_common_config_usage: false,
    syncs_common_config_from_live: false,
    live: &OpenClawLive,
    takeover: None,
    additive: Some(&OpenClawLive),
    mcp: None,
    skills: false,
    syncs_skill_files: true,
    prompt_file: Some(|| Ok(crate::openclaw_config::get_openclaw_dir().join("AGENTS.md"))),
    paths: || {
        Ok(LivePaths {
            dir: crate::openclaw_config::get_openclaw_dir(),
            files: vec![crate::openclaw_config::get_openclaw_config_path()],
        })
    },
    skills_dir: || {
        skills_dir_with_override(
            crate::settings::get_openclaw_override_dir(),
            home().join(".openclaw").join("skills"),
        )
    },
    base_url: StreamCheckService::openclaw_base_url,
    usage_credentials,
    proxy: ProxyProfile::new(ApiFamily::OpenAi),
    deeplink_settings: crate::deeplink::provider::build_additive_app_settings,
    deeplink_meta: None,
    terminal_env: TerminalEnv::NONE,
    tray: None,
    doctor: DoctorProfile {
        json_is_json5: true,
        ..DoctorProfile::DEFAULT
    },
    sessions: Some(SessionHooks {
        scan: crate::session_manager::providers::openclaw::scan_sessions,
        roots: || vec![crate::openclaw_config::get_openclaw_dir().join("agents")],
        load_messages: crate::session_manager::providers::openclaw::load_messages,
        delete: crate::session_manager::providers::openclaw::delete_session,
        sqlite: None,
    }),
    subscription_quota: None,
    env_conflict_keywords: &[],
    deeplink_merge: Some(crate::deeplink::provider::merge_additive_config),
};

/// OpenClaw (openclaw.json) flattens credentials at the top level, camelCase.
fn usage_credentials(settings: &Value) -> (String, String) {
    (
        str_at(settings.get("baseUrl")),
        str_at(settings.get("apiKey")),
    )
}
