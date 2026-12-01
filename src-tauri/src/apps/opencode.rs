//! OpenCode (additive mode).

use serde_json::Value;

use super::{SessionHooks, SqliteSessionHooks, home, skills_dir_with_override, str_at, ApiFamily, AppEntry, AppType, ProxyProfile, TerminalEnv, DoctorProfile};
use crate::services::app_registry::{LivePaths, McpProjection};
use crate::services::provider::live::OpenCodeLive;
use crate::services::stream_check::StreamCheckService;

pub(crate) static ENTRY: AppEntry = AppEntry {
    app: AppType::OpenCode,
    id: "opencode",
    display_name: "OpenCode",
    parse_aliases: &[],
    visible_by_default: true,
    legacy_snippet: true,
    legacy_common_config_usage: false,
    syncs_common_config_from_live: false,
    live: &OpenCodeLive,
    takeover: None,
    additive: Some(&OpenCodeLive),
    mcp: Some(McpProjection {
        sync_server: crate::mcp::sync_single_server_to_opencode,
        remove_server: crate::mcp::remove_server_from_opencode,
        import: crate::mcp::import_from_opencode,
        apply_batch: None,
    }),
    skills: true,
    syncs_skill_files: true,
    prompt_file: Some(|| Ok(crate::opencode_config::get_opencode_dir().join("AGENTS.md"))),
    paths: || {
        Ok(LivePaths {
            dir: crate::opencode_config::get_opencode_dir(),
            files: vec![crate::opencode_config::get_opencode_config_path()],
        })
    },
    skills_dir: || {
        skills_dir_with_override(
            crate::settings::get_opencode_override_dir(),
            home().join(".config").join("opencode").join("skills"),
        )
    },
    base_url: StreamCheckService::opencode_base_url,
    usage_credentials,
    proxy: ProxyProfile {
        session_logs_omit_cache_creation: true,
        ..ProxyProfile::new(ApiFamily::OpenAi)
    },
    deeplink_settings: crate::deeplink::provider::build_opencode_settings,
    deeplink_meta: None,
    terminal_env: TerminalEnv::NONE,
    tray: None,
    doctor: DoctorProfile {
        json_is_json5: true,
        ..DoctorProfile::DEFAULT
    },
    sessions: Some(SessionHooks {
        scan: crate::session_manager::providers::opencode::scan_sessions,
        roots: || vec![crate::session_manager::providers::opencode::get_opencode_data_dir()],
        load_messages: crate::session_manager::providers::opencode::load_messages,
        delete: crate::session_manager::providers::opencode::delete_session,
        sqlite: Some(SqliteSessionHooks {
            load_messages: crate::session_manager::providers::opencode::load_messages_sqlite,
            delete: crate::session_manager::providers::opencode::delete_session_sqlite,
            db_path: crate::session_manager::providers::opencode::get_opencode_db_path,
        }),
    }),
    subscription_quota: None,
    env_conflict_keywords: &[],
    deeplink_merge: Some(crate::deeplink::provider::merge_additive_config),
};

/// OpenCode (OMO) nests credentials under `options` (the SDK options object).
fn usage_credentials(settings: &Value) -> (String, String) {
    let options = settings.get("options");
    (
        str_at(options.and_then(|o| o.get("baseURL"))),
        str_at(options.and_then(|o| o.get("apiKey"))),
    )
}
