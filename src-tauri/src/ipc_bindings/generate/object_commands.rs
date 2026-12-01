//! Wrappers for the remaining commands the UI calls (NX-05, REF-04 phase 2).
//!
//! Unlike the positional wrappers in `ipc_bindings.rs`, these take the
//! command's arguments as one object (`commands.getMcpServers({ app })`), so
//! TypeScript checks every argument name and type against this table, and
//! the `object_command_args_match_rust_signatures` test checks the table
//! against the `#[tauri::command]` signatures: renaming an argument in Rust
//! fails `cargo test` instead of silently sending `undefined`.
//!
//! Return types: `cmd` entries return the Rust type (a primitive or a ts-rs
//! DTO). `cmd_untyped` entries return a DTO that does not derive `ts_rs::TS`
//! yet; their wrapper takes the frontend type as a type argument
//! (`commands.getMcpServers<McpServersMap>(…)`). See docs/dev/architecture.md
//! ("Typed IPC").

use super::ty;

pub(in crate::ipc_bindings) struct ObjCmd {
    pub name: &'static str,
    /// (camelCase arg name with a `?` suffix when optional, TS type)
    pub args: Vec<(&'static str, String)>,
    /// `None`: the return DTO is not generated; the wrapper is generic.
    pub ret: Option<String>,
}

fn cmd(name: &'static str, args: Vec<(&'static str, String)>, ret: String) -> ObjCmd {
    ObjCmd {
        name,
        args,
        ret: Some(ret),
    }
}

fn cmd_untyped(name: &'static str, args: Vec<(&'static str, String)>) -> ObjCmd {
    ObjCmd {
        name,
        args,
        ret: None,
    }
}

fn s() -> String {
    "string".into()
}
fn num() -> String {
    "number".into()
}
fn boolean() -> String {
    "boolean".into()
}
fn void() -> String {
    "void".into()
}
fn unknown() -> String {
    "unknown".into()
}
fn opt(t: String) -> String {
    format!("{t} | null")
}
fn array(t: String) -> String {
    if t.contains(' ') {
        format!("({t})[]")
    } else {
        format!("{t}[]")
    }
}
fn record(t: String) -> String {
    format!("Record<string, {t}>")
}

/// Render one wrapper as a member of the generated `commands` object.
pub(in crate::ipc_bindings) fn render(c: &ObjCmd, key: &str) -> String {
    let (generic, ret) = match &c.ret {
        Some(r) => (String::new(), r.clone()),
        None => ("<R = unknown>".to_string(), "R".to_string()),
    };
    if c.args.is_empty() {
        return format!("  {key}: {generic}() => invoke<{ret}>(\"{}\"),\n", c.name);
    }
    let fields = c
        .args
        .iter()
        .map(|(n, t)| format!("{n}: {t}"))
        .collect::<Vec<_>>()
        .join("; ");
    let optional = if c.args.iter().all(|(n, _)| n.ends_with('?')) {
        "?"
    } else {
        ""
    };
    format!(
        "  {key}: {generic}(args{optional}: {{ {fields} }}) => invoke<{ret}>(\"{}\", args),\n",
        c.name
    )
}

/// Generated DTO names a wrapper refers to (for the import list).
pub(in crate::ipc_bindings) fn referenced_types(c: &ObjCmd) -> Vec<String> {
    const BUILTIN: &[&str] = &["Record", "Array", "Partial"];
    let mut out = Vec::new();
    for t in c.args.iter().map(|(_, t)| t).chain(c.ret.iter()) {
        for word in t.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_') {
            if word.starts_with(|ch: char| ch.is_ascii_uppercase()) && !BUILTIN.contains(&word) {
                out.push(word.to_string());
            }
        }
    }
    out
}

/// One entry per command, grouped by the `src/commands` file defining it.
#[rustfmt::skip]
pub(in crate::ipc_bindings) fn object_commands() -> Vec<ObjCmd> {
    vec![
        // commands/activity.rs
        cmd("clear_activity", vec![], num()),
        cmd("get_unread_activity_count", vec![], num()),
        cmd_untyped("list_activity", vec![("limit?", opt(num()))]),
        cmd("mark_all_activity_read", vec![], num()),
        // commands/apps.rs
        cmd("get_app_capabilities", vec![], array(ty::<crate::commands::AppInfo>())),
        // commands/auth.rs
        cmd_untyped("auth_get_status", vec![("authProvider", s())]),
        cmd_untyped("auth_list_accounts", vec![("authProvider", s())]),
        cmd("auth_logout", vec![("authProvider", s())], void()),
        cmd_untyped("auth_poll_for_account", vec![("authProvider", s()), ("deviceCode", s()), ("githubDomain?", opt(s()))]),
        cmd("auth_remove_account", vec![("authProvider", s()), ("accountId", s())], void()),
        cmd("auth_set_default_account", vec![("authProvider", s()), ("accountId", s())], void()),
        cmd_untyped("auth_start_login", vec![("authProvider", s()), ("githubDomain?", opt(s()))]),
        // commands/balance.rs
        cmd_untyped("get_balance", vec![("baseUrl", s()), ("apiKey", s())]),
        // commands/catalog.rs
        cmd_untyped("get_catalog", vec![]),
        cmd_untyped("refresh_catalog", vec![]),
        // commands/codex_oauth.rs
        cmd_untyped("get_codex_oauth_models", vec![("accountId?", opt(s()))]),
        cmd_untyped("get_codex_oauth_quota", vec![("accountId?", opt(s()))]),
        // commands/coding_plan.rs
        cmd_untyped("get_coding_plan_quota", vec![("baseUrl", s()), ("apiKey", s()), ("accessKeyId?", opt(s())), ("secretAccessKey?", opt(s())), ("codingPlanProvider?", opt(s())), ("teamOrganizationId?", opt(s())), ("teamProjectId?", opt(s()))]),
        // commands/collab.rs
        cmd("check_team_bundle_updates", vec![], array(ty::<crate::services::team_bundle::TeamSubscription>())),
        cmd("delete_team_signing_key", vec![], void()),
        cmd("export_signed_team_bundle", vec![("team", s()), ("bundleVersion", num()), ("path", s()), ("passphrase", s())], s()),
        cmd("generate_team_signing_key", vec![("passphrase", s()), ("replace", boolean())], ty::<crate::services::team_bundle::signing::TeamSigningKey>()),
        cmd("get_folder_sync_settings", vec![], ty::<crate::services::sync_folder::FolderSyncSettings>()),
        cmd("get_team_policy_status", vec![], ty::<crate::commands::TeamPolicyStatus>()),
        cmd("get_team_signing_key", vec![], opt(ty::<crate::services::team_bundle::signing::TeamSigningKey>())),
        cmd("preview_team_join", vec![("url", s()), ("publicKey", s())], ty::<crate::services::team_bundle::BundlePreview>()),
        cmd("set_folder_sync_settings", vec![("enabled", boolean()), ("path", s()), ("autoSync", boolean())], ty::<crate::services::sync_folder::FolderSyncSettings>()),
        cmd("sign_team_bundle_file", vec![("path", s()), ("passphrase", s())], s()),
        // commands/config.rs
        cmd("extract_common_config_snippet", vec![("appType", s()), ("settingsConfig?", opt(s()))], s()),
        cmd("get_app_config_path", vec![], s()),
        cmd("get_claude_code_config_path", vec![], s()),
        cmd("get_claude_common_config_snippet", vec![], opt(s())),
        cmd("get_common_config_snippet", vec![("appType", s())], opt(s())),
        cmd("get_config_dir", vec![("app", s())], s()),
        cmd("open_app_config_folder", vec![], boolean()),
        cmd("open_config_folder", vec![("app", s())], boolean()),
        cmd("pick_directory", vec![("defaultPath?", opt(s()))], opt(s())),
        cmd("set_claude_common_config_snippet", vec![("snippet", s())], void()),
        cmd("set_common_config_snippet", vec![("appType", s()), ("snippet", s())], void()),
        cmd("update_toml_common_config_snippet", vec![("configToml", s()), ("snippetToml", s()), ("enabled", boolean())], s()),
        // commands/copilot.rs
        cmd_untyped("copilot_get_auth_status", vec![]),
        cmd_untyped("copilot_get_models", vec![]),
        cmd_untyped("copilot_get_models_for_account", vec![("accountId", s())]),
        cmd("copilot_get_token", vec![], s()),
        cmd("copilot_get_token_for_account", vec![("accountId", s())], s()),
        cmd_untyped("copilot_get_usage", vec![]),
        cmd_untyped("copilot_get_usage_for_account", vec![("accountId", s())]),
        cmd("copilot_is_authenticated", vec![], boolean()),
        cmd_untyped("copilot_list_accounts", vec![]),
        cmd("copilot_logout", vec![], void()),
        cmd_untyped("copilot_poll_for_account", vec![("deviceCode", s()), ("githubDomain?", opt(s()))]),
        cmd("copilot_poll_for_auth", vec![("deviceCode", s()), ("githubDomain?", opt(s()))], boolean()),
        cmd("copilot_remove_account", vec![("accountId", s())], void()),
        cmd("copilot_set_default_account", vec![("accountId", s())], void()),
        cmd_untyped("copilot_start_device_flow", vec![("githubDomain?", opt(s()))]),
        // commands/declarative_apps.rs (CA-19, CA-20, CA-21)
        cmd("install_catalog_plugin", vec![("id", s())], array(ty::<crate::services::declarative_apps::plugins::PluginInfo>())),
        cmd("list_catalog_plugins", vec![], array(ty::<crate::services::declarative_apps::catalog_plugins::CatalogPluginInfo>())),
        cmd("list_plugin_usage_templates", vec![], array(ty::<crate::services::declarative_apps::plugins::PluginUsageTemplate>())),
        cmd("remove_catalog_plugin", vec![("id", s())], array(ty::<crate::services::declarative_apps::plugins::PluginInfo>())),
        cmd("set_declarative_skills", vec![("appId", s()), ("directories", array(s()))], ty::<crate::services::declarative_apps::DeclarativeAppState>()),
        // commands/deeplink.rs
        cmd_untyped("import_from_deeplink_unified", vec![("request", unknown())]),
        cmd_untyped("merge_deeplink_config", vec![("request", unknown())]),
        cmd_untyped("parse_deeplink", vec![("url", s())]),
        // commands/env.rs
        cmd_untyped("check_env_conflicts", vec![("app", s())]),
        cmd_untyped("delete_env_vars", vec![("conflicts", array(unknown()))]),
        cmd("restore_env_backup", vec![("backupPath", s())], void()),
        // commands/failover.rs
        cmd("add_to_failover_queue", vec![("appType", s()), ("providerId", s())], void()),
        cmd("get_auto_failover_enabled", vec![("appType", s())], boolean()),
        cmd("get_available_providers_for_failover", vec![("appType", s())], array(ty::<crate::provider::Provider>())),
        cmd("get_failover_policy", vec![("appType", s())], ty::<crate::proxy::types::FailoverPolicy>()),
        cmd_untyped("get_failover_queue", vec![("appType", s())]),
        cmd("remove_from_failover_queue", vec![("appType", s()), ("providerId", s())], void()),
        cmd("set_auto_failover_enabled", vec![("appType", s()), ("enabled", boolean())], void()),
        cmd("set_failover_policy", vec![("appType", s()), ("policy", ty::<crate::proxy::types::FailoverPolicy>())], ty::<crate::proxy::types::FailoverPolicy>()),
        // commands/global_proxy.rs
        cmd("get_global_proxy_url", vec![], opt(s())),
        cmd_untyped("get_upstream_proxy_status", vec![]),
        cmd_untyped("scan_local_proxies", vec![]),
        cmd("set_global_proxy_url", vec![("url", s())], void()),
        cmd_untyped("test_proxy_url", vec![("url", s())]),
        // commands/hermes.rs
        cmd("get_hermes_live_provider_ids", vec![], array(s())),
        cmd("get_hermes_memory", vec![("kind", unknown())], s()),
        cmd_untyped("get_hermes_memory_limits", vec![]),
        cmd_untyped("get_hermes_model_config", vec![]),
        cmd("import_hermes_providers_from_live", vec![], num()),
        cmd("launch_hermes_dashboard", vec![], void()),
        cmd("open_hermes_web_ui", vec![("path?", opt(s()))], void()),
        cmd("set_hermes_memory", vec![("kind", unknown()), ("content", s())], void()),
        cmd_untyped("set_hermes_memory_enabled", vec![("kind", unknown()), ("enabled", boolean())]),
        // commands/import_export.rs
        cmd("create_db_backup", vec![], s()),
        cmd("delete_db_backup", vec![("filename", s())], void()),
        cmd_untyped("export_config_to_file", vec![("filePath", s()), ("includeSecrets?", opt(boolean()))]),
        cmd_untyped("import_config_from_file", vec![("filePath", s())]),
        cmd_untyped("list_db_backups", vec![]),
        cmd("open_file_dialog", vec![], opt(s())),
        cmd("open_zip_file_dialog", vec![], opt(s())),
        cmd("rename_db_backup", vec![("oldFilename", s()), ("newName", s())], s()),
        cmd("restore_db_backup", vec![("filename", s())], s()),
        cmd("save_file_dialog", vec![("defaultName", s())], opt(s())),
        cmd_untyped("sync_current_providers_live", vec![]),
        // commands/mcp.rs
        cmd("delete_claude_mcp_server", vec![("id", s())], boolean()),
        cmd("delete_mcp_server", vec![("id", s())], boolean()),
        cmd("delete_mcp_server_in_config", vec![("app", s()), ("id", s())], boolean()),
        cmd_untyped("get_claude_mcp_status", vec![]),
        cmd_untyped("get_mcp_config", vec![("app", s())]),
        cmd_untyped("get_mcp_servers", vec![]),
        cmd("import_mcp_from_apps", vec![], num()),
        cmd("read_claude_mcp_config", vec![], opt(s())),
        cmd("set_mcp_enabled", vec![("app", s()), ("id", s()), ("enabled", boolean())], boolean()),
        cmd("toggle_mcp_app", vec![("serverId", s()), ("app", s()), ("enabled", boolean())], void()),
        cmd("upsert_claude_mcp_server", vec![("id", s()), ("spec", unknown())], boolean()),
        cmd("upsert_mcp_server", vec![("server", unknown())], void()),
        cmd("upsert_mcp_server_in_config", vec![("app", s()), ("id", s()), ("spec", unknown()), ("syncOtherSide?", opt(boolean()))], boolean()),
        cmd("validate_mcp_command", vec![("cmd", s())], boolean()),
        // commands/mcp_registry.rs (EX-02, EX-04)
        cmd("mcp_oauth_sign_in", vec![("id", s())], ty::<crate::services::mcp_health::McpHealthResult>()),
        cmd("mcp_oauth_sign_out", vec![("id", s())], void()),
        cmd("get_project_mcp", vec![("projectDir", s())], ty::<crate::services::mcp_project::ProjectMcpState>()),
        cmd("set_project_mcp", vec![("projectDir", s()), ("app", ty::<crate::services::mcp_project::ProjectMcpApp>()), ("serverIds", array(s()))], ty::<crate::services::mcp_project::ProjectMcpState>()),
        // commands/misc.rs
        cmd("check_for_updates", vec![], boolean()),
        cmd("copy_text_to_clipboard", vec![("text", s())], boolean()),
        cmd_untyped("get_init_error", vec![]),
        cmd("get_migration_result", vec![], boolean()),
        cmd_untyped("get_skills_migration_result", vec![]),
        cmd_untyped("get_tool_versions", vec![("tools?", opt(array(s()))), ("wslShellByTool?", opt(record(unknown())))]),
        cmd("is_portable_mode", vec![], boolean()),
        cmd("open_external", vec![("url", s())], boolean()),
        cmd("open_provider_terminal", vec![("app", s()), ("providerId", s()), ("cwd?", opt(s()))], boolean()),
        cmd_untyped("probe_tool_installations", vec![("tools", array(s()))]),
        cmd("run_tool_lifecycle_action", vec![("tools", array(s())), ("action", s()), ("wslShellByTool?", opt(record(unknown())))], void()),
        cmd("set_window_theme", vec![("theme", s())], void()),
        // commands/model_fetch.rs
        cmd_untyped("fetch_models_for_config", vec![("baseUrl", s()), ("apiKey", s()), ("isFullUrl?", opt(boolean())), ("modelsUrl?", opt(s())), ("customUserAgent?", opt(s()))]),
        // commands/omo.rs
        cmd("disable_current_omo", vec![], void()),
        cmd("disable_current_omo_slim", vec![], void()),
        cmd("get_current_omo_provider_id", vec![], s()),
        cmd("get_current_omo_slim_provider_id", vec![], s()),
        cmd_untyped("read_omo_local_file", vec![]),
        cmd_untyped("read_omo_slim_local_file", vec![]),
        // commands/openclaw.rs
        cmd_untyped("get_openclaw_agents_defaults", vec![]),
        cmd_untyped("get_openclaw_default_model", vec![]),
        cmd_untyped("get_openclaw_env", vec![]),
        cmd_untyped("get_openclaw_live_provider", vec![("providerId", s())]),
        cmd("get_openclaw_live_provider_ids", vec![], array(s())),
        cmd_untyped("get_openclaw_model_catalog", vec![]),
        cmd_untyped("get_openclaw_tools", vec![]),
        cmd("import_openclaw_providers_from_live", vec![], num()),
        cmd_untyped("scan_openclaw_config_health", vec![]),
        cmd_untyped("set_openclaw_agents_defaults", vec![("defaults", unknown())]),
        cmd_untyped("set_openclaw_default_model", vec![("model", unknown())]),
        cmd_untyped("set_openclaw_env", vec![("env", unknown())]),
        cmd_untyped("set_openclaw_model_catalog", vec![("catalog", record(unknown()))]),
        cmd_untyped("set_openclaw_tools", vec![("tools", unknown())]),
        // commands/plugin.rs
        cmd("apply_claude_onboarding_skip", vec![], boolean()),
        cmd("apply_claude_plugin_config", vec![("official", boolean())], boolean()),
        cmd("clear_claude_onboarding_skip", vec![], boolean()),
        // commands/profile.rs
        cmd("apply_profile", vec![("id", s()), ("scope", s())], array(s())),
        cmd("clear_current_profile", vec![("scope", s())], void()),
        cmd_untyped("create_profile", vec![("name", s()), ("scope", s())]),
        cmd("delete_profile", vec![("id", s())], void()),
        cmd("export_profile", vec![("id", s())], s()),
        cmd("get_profile_hook_script", vec![("shell", s())], s()),
        cmd_untyped("import_profile", vec![("json", s())]),
        cmd_untyped("list_profiles", vec![]),
        cmd_untyped("update_profile", vec![("id", s()), ("name?", opt(s())), ("resnapshot?", opt(boolean())), ("scope?", opt(s()))]),
        // commands/prompt.rs
        cmd("delete_prompt", vec![("app", s()), ("id", s())], void()),
        cmd("enable_prompt", vec![("app", s()), ("id", s())], void()),
        cmd("get_current_prompt_file_content", vec![("app", s())], opt(s())),
        cmd_untyped("get_prompts", vec![("app", s())]),
        cmd_untyped(
            "restore_prompt_version",
            vec![("app", s()), ("promptId", s()), ("versionId", num())],
        ),
        cmd("import_prompt_from_file", vec![("app", s())], s()),
        cmd("upsert_prompt", vec![("app", s()), ("id", s()), ("prompt", unknown())], void()),
        cmd("set_prompt_enabled", vec![("app", s()), ("id", s()), ("enabled", boolean())], void()),
        cmd("reorder_prompts", vec![("app", s()), ("ids", array(s()))], void()),
        cmd("set_prompt_compose", vec![("app", s()), ("enabled", boolean())], void()),
        cmd("get_prompt_settings", vec![("app", s())], ty::<crate::services::prompt::PromptSettings>()),
        cmd("set_prompt_variables", vec![("variables", record(s()))], void()),
        // commands/provider.rs
        cmd("add_custom_endpoint", vec![("app", s()), ("providerId", s()), ("url", s())], void()),
        cmd("delete_universal_provider", vec![("id", s())], boolean()),
        cmd("ensure_claude_desktop_official_provider", vec![], boolean()),
        cmd("ensure_codex_official_provider", vec![], boolean()),
        cmd_untyped("get_claude_desktop_default_routes", vec![]),
        cmd_untyped("get_claude_desktop_status", vec![]),
        cmd("get_custom_endpoints", vec![("app", s()), ("providerId", s())], array(ty::<crate::settings::CustomEndpoint>())),
        cmd("get_opencode_live_provider_ids", vec![], array(s())),
        cmd_untyped("get_universal_provider", vec![("id", s())]),
        cmd_untyped("get_universal_providers", vec![]),
        cmd("import_claude_desktop_providers_from_claude", vec![], num()),
        cmd("import_default_config", vec![("app", s())], boolean()),
        cmd("import_opencode_providers_from_live", vec![], num()),
        cmd_untyped("queryProviderUsage", vec![("providerId", s()), ("app", s())]),
        cmd_untyped("read_live_provider_settings", vec![("app", s())]),
        cmd("remove_custom_endpoint", vec![("app", s()), ("providerId", s()), ("url", s())], void()),
        cmd("remove_provider_from_live_config", vec![("app", s()), ("id", s())], boolean()),
        cmd_untyped("switch_provider", vec![("app", s()), ("id", s())]),
        cmd("sync_universal_provider", vec![("id", s())], boolean()),
        cmd_untyped("testUsageScript", vec![("providerId", s()), ("app", s()), ("scriptCode", s()), ("timeout?", opt(num())), ("apiKey?", opt(s())), ("baseUrl?", opt(s())), ("accessToken?", opt(s())), ("userId?", opt(s())), ("templateType?", opt(s()))]),
        cmd_untyped("test_api_endpoints", vec![("urls", array(s())), ("timeoutSecs?", opt(num()))]),
        cmd("update_endpoint_last_used", vec![("app", s()), ("providerId", s()), ("url", s())], void()),
        cmd("update_providers_sort_order", vec![("app", s()), ("updates", array(unknown()))], boolean()),
        cmd("upsert_universal_provider", vec![("provider", unknown())], boolean()),
        // commands/proxy.rs
        cmd_untyped("get_circuit_breaker_config", vec![]),
        cmd("get_circuit_breaker_stats", vec![("providerId", s()), ("appType", s())], opt(ty::<crate::proxy::circuit_breaker::CircuitBreakerStats>())),
        cmd("get_default_cost_multiplier", vec![("appType", s())], s()),
        cmd("get_pricing_model_source", vec![("appType", s())], s()),
        cmd_untyped("get_provider_health", vec![("providerId", s()), ("appType", s())]),
        cmd("get_proxy_config_for_app", vec![("appType", s())], ty::<crate::proxy::types::AppProxyConfig>()),
        cmd("get_proxy_remote_access_token", vec![], s()),
        cmd("get_proxy_running_elsewhere", vec![], opt(ty::<crate::proxy::instance_lock::ProxyInstanceInfo>())),
        cmd("reset_circuit_breaker", vec![("providerId", s()), ("appType", s())], void()),
        cmd("rotate_proxy_remote_access_token", vec![], s()),
        cmd("set_default_cost_multiplier", vec![("appType", s()), ("value", s())], void()),
        cmd("set_pricing_model_source", vec![("appType", s()), ("value", s())], void()),
        cmd("stop_proxy_server", vec![], void()),
        cmd("switch_proxy_provider", vec![("appType", s()), ("providerId", s())], void()),
        cmd("update_circuit_breaker_config", vec![("config", unknown())], void()),
        cmd("update_proxy_config_for_app", vec![("config", ty::<crate::proxy::types::AppProxyConfig>())], void()),
        // commands/remote_access.rs
        cmd("create_client_key", vec![("name", s()), ("scopes", array(s()))], ty::<crate::proxy::client_keys::CreatedClientKey>()),
        cmd("create_pairing_qr", vec![], ty::<crate::commands::PairingInfo>()),
        cmd("get_web_dashboard_enabled", vec![], boolean()),
        cmd("list_client_keys", vec![], array(ty::<crate::database::dao::client_keys::ClientKeyRecord>())),
        cmd("revoke_client_key", vec![("id", s())], void()),
        cmd("set_web_dashboard_enabled", vec![("enabled", boolean())], void()),
        // commands/s3_sync.rs
        cmd_untyped("s3_sync_download", vec![]),
        cmd_untyped("s3_sync_fetch_remote_info", vec![]),
        cmd_untyped("s3_sync_save_settings", vec![("settings", unknown()), ("passwordTouched?", opt(boolean()))]),
        cmd_untyped("s3_sync_upload", vec![]),
        cmd_untyped("s3_test_connection", vec![("settings", unknown()), ("preserveEmptyPassword?", opt(boolean()))]),
        // commands/secure_storage.rs
        cmd_untyped("get_secure_storage_status", vec![]),
        cmd_untyped("set_secure_storage", vec![("enabled", boolean())]),
        // commands/agent_config.rs (AG-04, AG-05, AG-08)
        cmd("get_claude_hooks", vec![], ty::<crate::services::claude_hooks::HooksOverview>()),
        cmd("upsert_claude_hook", vec![("hook", ty::<crate::services::live_overlay::ManagedHook>())], ty::<crate::services::live_overlay::ManagedHook>()),
        cmd("set_claude_hook_enabled", vec![("id", s()), ("enabled", boolean())], void()),
        cmd("delete_claude_hook", vec![("id", s())], void()),
        cmd("adopt_claude_hook", vec![("hook", ty::<crate::services::claude_hooks::LiveHook>())], ty::<crate::services::live_overlay::ManagedHook>()),
        cmd("test_claude_hook", vec![("event", s()), ("matcher?", opt(s())), ("command", s()), ("timeout?", opt(num()))], ty::<crate::services::claude_hooks::HookRunResult>()),
        cmd("get_permission_presets", vec![], ty::<crate::services::permission_presets::PresetStatus>()),
        cmd("preview_permission_preset", vec![("app", s()), ("presetId?", opt(s())), ("projectDir?", opt(s()))], ty::<crate::services::provider::LiveChangePreview>()),
        cmd("set_permission_preset", vec![("app", s()), ("presetId?", opt(s())), ("projectDir?", opt(s()))], void()),
        cmd("list_codex_profiles", vec![], array(ty::<crate::services::codex_profiles::CodexProfileEntry>())),
        cmd("set_codex_profile_exposed", vec![("providerId", s()), ("exposed", boolean())], void()),
        // OB-03
        cmd("get_claude_status_line", vec![], ty::<crate::services::statusline::ClaudeStatusLineInfo>()),
        cmd("set_claude_status_line", vec![("enabled", boolean())], ty::<crate::services::statusline::ClaudeStatusLineInfo>()),
        // commands/project_pin.rs
        cmd("list_project_pins", vec![("projectDir", s())], array(ty::<crate::services::project_pin::ProjectPin>())),
        cmd("pin_project_provider", vec![("projectDir", s()), ("app", s()), ("provider", s())], ty::<crate::services::project_pin::PinOutcome>()),
        cmd("unpin_project_provider", vec![("projectDir", s()), ("app", s())], void()),
        // commands/library.rs
        cmd("list_library_items", vec![("kind", ty::<crate::database::dao::library::LibraryKind>())], array(ty::<crate::services::library::LibraryEntry>())),
        cmd("save_library_item", vec![("kind", ty::<crate::database::dao::library::LibraryKind>()), ("item", ty::<crate::database::dao::library::LibraryItem>())], ty::<crate::database::dao::library::LibraryItem>()),
        cmd("delete_library_item", vec![("kind", ty::<crate::database::dao::library::LibraryKind>()), ("id", s())], void()),
        cmd("set_library_item_enabled", vec![("kind", ty::<crate::database::dao::library::LibraryKind>()), ("id", s()), ("app", s()), ("enabled", boolean())], ty::<crate::database::dao::library::LibraryItem>()),
        cmd("import_library_items", vec![("kind", ty::<crate::database::dao::library::LibraryKind>()), ("app", s())], ty::<crate::services::library::LibraryImportResult>()),
        cmd("list_library_versions", vec![("kind", ty::<crate::database::dao::library::LibraryKind>()), ("id", s())], array(ty::<crate::database::dao::library::LibraryVersion>())),
        cmd("restore_library_version", vec![("kind", ty::<crate::database::dao::library::LibraryKind>()), ("id", s()), ("versionId", num())], ty::<crate::database::dao::library::LibraryItem>()),
        cmd("set_library_item_in_project", vec![("kind", ty::<crate::database::dao::library::LibraryKind>()), ("id", s()), ("app", s()), ("projectDir", s()), ("enabled", boolean())], void()),
        // commands/session_manager.rs
        cmd("delete_session", vec![("providerId", s()), ("sessionId", s()), ("sourcePath", s())], boolean()),
        cmd_untyped("delete_sessions", vec![("items", array(unknown()))]),
        cmd("export_session", vec![("providerId", s()), ("sessionId", s()), ("sourcePath", s()), ("title?", opt(s())), ("projectDir?", opt(s())), ("format", r#""markdown" | "html""#.into()), ("mask", boolean())], opt(s())),
        cmd_untyped("get_session_messages", vec![("providerId", s()), ("sourcePath", s())]),
        cmd("launch_session_terminal", vec![("command", s()), ("cwd?", opt(s())), ("customConfig?", opt(s()))], boolean()),
        cmd("launch_session_with_provider", vec![("app", s()), ("providerId", s()), ("command", s()), ("cwd?", opt(s()))], boolean()),
        cmd_untyped("list_sessions", vec![]),
        cmd("list_session_annotations", vec![], array(ty::<crate::database::dao::session_annotations::SessionAnnotation>())),
        cmd("set_session_annotation", vec![("annotation", ty::<crate::database::dao::session_annotations::SessionAnnotation>())], ty::<crate::database::dao::session_annotations::SessionAnnotation>()),
        cmd("plan_session_cleanup", vec![("filter", ty::<crate::session_manager::cleanup::CleanupFilter>())], ty::<crate::session_manager::cleanup::CleanupPlan>()),
        cmd("run_session_cleanup", vec![("targets", array(ty::<crate::session_manager::cleanup::CleanupTarget>()))], ty::<crate::session_manager::cleanup::CleanupResult>()),
        // commands/settings.rs
        cmd_untyped("check_app_update", vec![("locale?", opt(s()))]),
        cmd("check_app_update_available", vec![], opt(s())),
        cmd("get_app_config_dir_override", vec![], opt(s())),
        cmd("get_auto_launch_status", vec![], boolean()),
        cmd_untyped("get_log_config", vec![]),
        cmd_untyped("get_optimizer_config", vec![]),
        cmd_untyped("get_rectifier_config", vec![]),
        cmd("has_codex_unify_history_backup", vec![], boolean()),
        cmd("install_update_and_restart", vec![], boolean()),
        cmd("restart_app", vec![], boolean()),
        cmd_untyped("restore_codex_unified_history", vec![]),
        cmd("set_app_config_dir_override", vec![("path?", opt(s()))], boolean()),
        cmd("set_auto_launch", vec![("enabled", boolean())], boolean()),
        cmd("set_log_config", vec![("config", unknown())], boolean()),
        cmd("set_optimizer_config", vec![("config", unknown())], boolean()),
        cmd("set_rectifier_config", vec![("config", unknown())], boolean()),
        // commands/skill.rs
        cmd("add_skill_repo", vec![("repo", unknown())], boolean()),
        cmd_untyped("check_skill_updates", vec![]),
        cmd("delete_skill_backup", vec![("backupId", s())], boolean()),
        cmd_untyped("discover_available_skills", vec![]),
        cmd_untyped("get_cached_skill_updates", vec![]),
        cmd_untyped("get_installed_skills", vec![]),
        cmd_untyped("get_skill_backups", vec![]),
        cmd_untyped("get_skill_repos", vec![]),
        cmd_untyped("get_skills", vec![]),
        cmd_untyped("get_skills_for_app", vec![("app", s())]),
        cmd_untyped("import_skills_from_apps", vec![("imports", array(unknown()))]),
        cmd("install_skill", vec![("directory", s())], boolean()),
        cmd("install_skill_for_app", vec![("app", s()), ("directory", s())], boolean()),
        cmd_untyped("install_skill_unified", vec![("skill", unknown()), ("currentApp", s())]),
        cmd_untyped("install_skills_from_zip", vec![("filePath", s()), ("currentApp", s())]),
        // EX-09: skill editor and project skills
        cmd("validate_skill_md", vec![("content", s())], ty::<crate::services::skill::SkillMdCheck>()),
        cmd_untyped("create_skill", vec![("content", s()), ("apps", array(s()))]),
        cmd("get_skill_content", vec![("id", s())], s()),
        cmd_untyped("update_skill_content", vec![("id", s()), ("content", s())]),
        cmd("export_skill_zip", vec![("id", s()), ("filePath", s())], void()),
        cmd("install_skill_to_project", vec![("id", s()), ("projectDir", s()), ("app", s()), ("overwrite", boolean())], s()),
        cmd_untyped("migrate_skill_storage", vec![("target", ty::<crate::services::skill::SkillStorageLocation>())]),
        cmd("remove_skill_repo", vec![("owner", s()), ("name", s())], boolean()),
        cmd_untyped("restore_skill_backup", vec![("backupId", s()), ("currentApp", s())]),
        cmd_untyped("scan_unmanaged_skills", vec![]),
        cmd_untyped("search_skills_sh", vec![("query", s()), ("limit", num()), ("offset", num())]),
        cmd("toggle_skill_app", vec![("id", s()), ("app", s()), ("enabled", boolean())], boolean()),
        cmd_untyped("uninstall_skill", vec![("directory", s())]),
        cmd_untyped("uninstall_skill_for_app", vec![("app", s()), ("directory", s())]),
        cmd_untyped("uninstall_skill_unified", vec![("id", s())]),
        cmd_untyped("update_skill", vec![("id", s())]),
        // commands/stream_check.rs
        cmd_untyped("get_stream_check_config", vec![]),
        cmd("save_stream_check_config", vec![("config", unknown())], void()),
        cmd_untyped("stream_check_all_providers", vec![("appType", unknown()), ("proxyTargetsOnly", boolean())]),
        cmd_untyped("stream_check_provider", vec![("appType", unknown()), ("providerId", s())]),
        // commands/subscription.rs
        cmd_untyped("get_subscription_quota", vec![("tool", s())]),
        // commands/trash.rs
        cmd("delete_trash_item", vec![("id", s())], void()),
        cmd("empty_trash", vec![], num()),
        cmd_untyped("list_trash", vec![]),
        cmd("restore_trash_item", vec![("id", s())], void()),
        // commands/proxy_tools.rs
        cmd("get_otel_settings", vec![], ty::<crate::proxy::otel::OtelSettings>()),
        cmd("save_otel_settings", vec![("update", ty::<crate::proxy::otel::OtelUpdate>())], ty::<crate::proxy::otel::OtelSettings>()),
        // commands/usage_controls.rs
        cmd("get_provider_uptime", vec![("appType", s()), ("days", num())], array(ty::<crate::database::dao::provider_uptime::ProviderUptime>())),
        // commands/usage.rs
        cmd("check_provider_limits", vec![("providerId", s()), ("appType", s())], ty::<crate::services::usage_stats::ProviderLimitStatus>()),
        cmd("delete_model_pricing", vec![("modelId", s())], void()),
        cmd_untyped("get_model_pricing", vec![]),
        cmd_untyped("get_model_stats", vec![("startDate?", opt(num())), ("endDate?", opt(num())), ("appType?", opt(s())), ("providerName?", opt(s())), ("model?", opt(s()))]),
        cmd_untyped("get_provider_stats", vec![("startDate?", opt(num())), ("endDate?", opt(num())), ("appType?", opt(s())), ("providerName?", opt(s())), ("model?", opt(s()))]),
        cmd_untyped("get_request_detail", vec![("requestId", s())]),
        cmd_untyped("get_request_logs", vec![("filters", unknown()), ("page", num()), ("pageSize", num())]),
        cmd_untyped("get_usage_data_sources", vec![]),
        cmd_untyped("get_usage_summary", vec![("startDate?", opt(num())), ("endDate?", opt(num())), ("appType?", opt(s())), ("providerName?", opt(s())), ("model?", opt(s()))]),
        cmd_untyped("get_usage_summary_by_app", vec![("startDate?", opt(num())), ("endDate?", opt(num())), ("providerName?", opt(s())), ("model?", opt(s()))]),
        cmd_untyped("get_usage_trends", vec![("startDate?", opt(num())), ("endDate?", opt(num())), ("appType?", opt(s())), ("providerName?", opt(s())), ("model?", opt(s()))]),
        cmd_untyped("sync_session_usage", vec![]),
        cmd("update_model_pricing", vec![("modelId", s()), ("displayName", s()), ("inputCost", s()), ("outputCost", s()), ("cacheReadCost", s()), ("cacheCreationCost", s())], void()),
        // commands/webdav_sync.rs
        cmd_untyped("webdav_sync_download", vec![]),
        cmd_untyped("webdav_sync_fetch_remote_info", vec![]),
        cmd_untyped("webdav_sync_save_settings", vec![("settings", unknown()), ("passwordTouched?", opt(boolean()))]),
        cmd_untyped("webdav_sync_upload", vec![]),
        cmd_untyped("webdav_test_connection", vec![("settings", unknown()), ("preserveEmptyPassword?", opt(boolean()))]),
        // commands/workspace.rs
        cmd("delete_daily_memory_file", vec![("filename", s())], void()),
        cmd_untyped("list_daily_memory_files", vec![]),
        cmd("open_workspace_directory", vec![("subdir", s())], boolean()),
        cmd("read_daily_memory_file", vec![("filename", s())], opt(s())),
        cmd("read_workspace_file", vec![("filename", s())], opt(s())),
        cmd_untyped("search_daily_memory_files", vec![("query", s())]),
        cmd("write_daily_memory_file", vec![("filename", s()), ("content", s())], void()),
        cmd("write_workspace_file", vec![("filename", s()), ("content", s())], void()),
        // lib.rs
        cmd("update_tray_menu", vec![], boolean()),
    ]
}
