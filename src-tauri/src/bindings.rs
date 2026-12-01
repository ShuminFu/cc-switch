//! Generated TypeScript bindings (REF-02).
//!
//! Commands annotated with `#[specta::specta]` are exported to
//! `src/lib/api/bindings/*.ts` by the test below, which also fails when the
//! committed file is stale, so a renamed Rust field breaks CI instead of
//! drifting silently. The runtime handler is still `generate_handler!`; specta
//! is only used for export, which lets modules migrate one at a time.

/// A JSON value that is serialised unchanged but typed as `T` in the generated
/// bindings (REF-02). Lets commands that build their result with `json!` expose a
/// precise TS type without changing their runtime output.
pub struct Shaped<T>(pub serde_json::Value, std::marker::PhantomData<T>);

impl<T> Shaped<T> {
    pub fn new(value: serde_json::Value) -> Self {
        Self(value, std::marker::PhantomData)
    }
}

impl<T> serde::Serialize for Shaped<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// Accepts any JSON value unchanged, so `Shaped<T>` also works as a command
/// argument whose Rust side stays untyped (REF-02).
impl<'de, T> serde::Deserialize<'de> for Shaped<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde_json::Value::deserialize(deserializer).map(Self::new)
    }
}

impl<T> Shaped<T> {
    pub fn into_inner(self) -> serde_json::Value {
        self.0
    }
}

impl<T: specta::Type> specta::Type for Shaped<T> {
    fn inline(
        type_map: &mut specta::TypeCollection,
        generics: specta::Generics,
    ) -> specta::datatype::DataType {
        T::inline(type_map, generics)
    }

    fn reference(
        type_map: &mut specta::TypeCollection,
        generics: &[specta::datatype::DataType],
    ) -> specta::datatype::reference::Reference {
        T::reference(type_map, generics)
    }
}

/// TS type of a partial update of `T` (REF-02): `T`'s object type with every
/// field optional, like TS `Partial<T>`. Only describes the type; use it as
/// `Shaped<PatchOf<T>>` so the command still receives the raw JSON object.
pub struct PatchOf<T>(std::marker::PhantomData<T>);

impl<T: specta::Type> specta::Type for PatchOf<T> {
    fn inline(
        type_map: &mut specta::TypeCollection,
        generics: specta::Generics,
    ) -> specta::datatype::DataType {
        use specta::datatype::{DataType, StructFields};
        use specta::internal::construct;

        let DataType::Struct(inner) = T::inline(type_map, generics) else {
            panic!("PatchOf<T> needs a struct type");
        };
        let StructFields::Named(named) = inner.fields() else {
            panic!("PatchOf<T> needs named fields");
        };
        let fields = named
            .fields()
            .iter()
            .map(|(name, field)| {
                (
                    name.clone(),
                    construct::field(
                        true,
                        field.flatten(),
                        field.deprecated().cloned(),
                        field.docs().clone(),
                        field.ty().cloned(),
                    ),
                )
            })
            .collect();
        DataType::Struct(construct::r#struct(
            inner.name().clone(),
            None,
            inner.generics().clone(),
            construct::struct_named(fields, named.tag().clone()),
        ))
    }
}

/// Exported as TS `unknown` (REF-24); see [`ExtraFields`].
pub struct TsUnknown;

impl specta::Type for TsUnknown {
    fn inline(
        _type_map: &mut specta::TypeCollection,
        _generics: specta::Generics,
    ) -> specta::datatype::DataType {
        specta::datatype::DataType::Unknown
    }
}

/// TS type for a `#[serde(flatten)] extra: HashMap<String, Value>` catch-all,
/// applied with `#[specta(type = crate::bindings::ExtraFields)]` (REF-24).
///
/// By default specta renders the flattened map as an intersection with a
/// `JsonValue` index signature, which narrows every named field to
/// `T & JsonValue` and rejects UI values that are not JSON-shaped in TS terms.
/// An `unknown` index signature keeps the named fields exact while still
/// admitting the unknown keys the backend round-trips. Runtime is unaffected.
pub type ExtraFields = std::collections::HashMap<String, TsUnknown>;

/// `{ success, message? }` from connection tests
#[derive(serde::Serialize, specta::Type)]
#[serde(rename = "SyncTestResult")]
#[allow(dead_code)]
pub struct SyncTestResultShape {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

/// Result of a sync upload/download
#[derive(serde::Serialize, specta::Type)]
#[serde(rename = "SyncTransferResult", rename_all = "camelCase")]
#[allow(dead_code)]
pub struct SyncTransferResultShape {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_path: Option<String>,
    /// Safety backup made before a download replaced the local data (SYNC-F1)
    #[serde(skip_serializing_if = "Option::is_none")]
    backup_id: Option<String>,
}

/// `{ success: true }`
#[derive(serde::Serialize, specta::Type)]
#[serde(rename = "SuccessResult")]
#[allow(dead_code)]
pub struct SuccessShape {
    success: bool,
}

/// Remote snapshot summary, or `{ empty: true }` when nothing has been uploaded
#[derive(serde::Serialize, specta::Type)]
#[serde(untagged, rename = "RemoteSnapshotResult")]
#[allow(dead_code)]
pub enum RemoteInfoShape {
    Info(RemoteSnapshotInfoShape),
    Empty { empty: bool },
}

#[derive(serde::Serialize, specta::Type)]
#[serde(rename = "RemoteSnapshotInfo", rename_all = "camelCase")]
#[allow(dead_code)]
pub struct RemoteSnapshotInfoShape {
    device_name: String,
    created_at: String,
    snapshot_id: String,
    version: u32,
    protocol_version: u32,
    db_compat_version: Option<u32>,
    compatible: bool,
    artifacts: Vec<String>,
    layout: RemoteLayoutShape,
    remote_path: String,
}

#[derive(serde::Serialize, specta::Type)]
#[serde(rename = "RemoteSnapshotLayout", rename_all = "lowercase")]
#[allow(dead_code)]
pub enum RemoteLayoutShape {
    Current,
    Legacy,
}

/// Result of exporting / importing the config database
#[derive(serde::Serialize, specta::Type)]
#[serde(rename = "ConfigTransferResult", rename_all = "camelCase")]
#[allow(dead_code)]
pub struct ConfigTransferShape {
    success: bool,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    backup_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
}

#[cfg(test)]
mod shaped_tests {
    use super::Shaped;

    /// `Shaped` 作为入参/返回值都原样传递 JSON（REF-02）
    #[test]
    fn shaped_round_trips_any_json_unchanged() {
        let raw = r#"{"type":"stdio","command":"npx","x":[1,null]}"#;
        let shaped: Shaped<crate::app_config::McpServerSpecShape> =
            serde_json::from_str(raw).unwrap();
        assert_eq!(serde_json::to_string(&shaped).unwrap(), raw);
        assert_eq!(shaped.into_inner()["command"], "npx");
    }
}

#[cfg(test)]
mod tests {
    use specta_typescript::Typescript;
    use tauri_specta::{collect_commands, Builder};

    fn check(builder: Builder<tauri::Wry>, file: &str) {
        let path = std::path::Path::new("../src/lib/api/bindings").join(file);
        let before = std::fs::read_to_string(&path).ok();
        builder
            .export(
                Typescript::default()
                    .header("// @ts-nocheck\n/* eslint-disable */")
                    // usize/u64 字段在 JSON 中本来就是 number
                    .bigint(specta_typescript::BigIntExportBehavior::Number),
                &path,
            )
            .expect("export bindings");
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            before.as_deref(),
            Some(after.as_str()),
            "{file} was out of date and has been regenerated; commit the new version"
        );
    }

    #[test]
    fn profile_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::profile::list_profiles,
                crate::commands::profile::get_profile_status,
                crate::commands::profile::export_profile_bundle,
                crate::commands::profile::import_profile_bundle,
                crate::commands::profile::create_profile,
                crate::commands::profile::update_profile,
                crate::commands::profile::delete_profile,
                crate::commands::profile::clear_current_profile,
                crate::commands::profile::apply_profile,
                crate::commands::profile::apply_profile_all_scopes,
                crate::commands::profile::profile_share_link,
                crate::commands::profile::publish_shared_project,
                crate::commands::profile::list_shared_projects,
                crate::commands::profile::import_shared_project,
                crate::commands::profile::unpublish_shared_project,
            ]),
            "profiles.ts",
        );
    }

    #[test]
    fn session_manager_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::session_manager::list_sessions,
                crate::commands::session_manager::get_session_disk_usage,
                crate::commands::session_manager::get_session_messages,
                crate::commands::session_manager::get_session_messages_page,
                crate::commands::session_manager::export_session,
                crate::commands::session_manager::export_sessions,
                crate::commands::session_manager::get_session_message_full,
                crate::commands::session_manager::launch_session_terminal,
                crate::commands::session_manager::delete_session,
                crate::commands::session_manager::delete_sessions,
                crate::commands::session_manager::get_session_scan_issues,
                crate::commands::session_manager::list_session_annotations,
                crate::commands::session_manager::set_session_annotation,
            ]),
            "sessions.ts",
        );
    }

    #[test]
    fn auth_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::auth::auth_start_login,
                crate::commands::auth::auth_poll_for_account,
                crate::commands::auth::auth_list_accounts,
                crate::commands::auth::auth_get_status,
                crate::commands::auth::auth_remove_account,
                crate::commands::auth::auth_set_default_account,
                crate::commands::auth::auth_logout,
            ]),
            "auth.ts",
        );
    }

    #[test]
    fn balance_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new()
                .commands(collect_commands![crate::commands::balance::get_balance,]),
            "balance.ts",
        );
    }

    #[test]
    fn preset_feed_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::preset_feed::get_preset_feed_status,
                crate::commands::preset_feed::check_preset_feed_now,
            ]),
            "preset_feed.ts",
        );
    }

    #[test]
    fn codex_oauth_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::codex_oauth::get_codex_oauth_quota,
                crate::commands::codex_oauth::get_codex_oauth_models,
            ]),
            "codex_oauth.ts",
        );
    }

    #[test]
    fn coding_plan_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::coding_plan::get_coding_plan_quota,
            ]),
            "coding_plan.ts",
        );
    }

    #[test]
    fn config_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::config::get_claude_config_status,
                crate::commands::config::get_config_status,
                crate::commands::config::get_claude_code_config_path,
                crate::commands::config::get_config_dir,
                crate::commands::config::open_config_folder,
                crate::commands::config::pick_directory,
                crate::commands::config::get_app_config_path,
                crate::commands::config::open_app_config_folder,
                crate::commands::config::get_claude_common_config_snippet,
                crate::commands::config::set_claude_common_config_snippet,
                crate::commands::config::get_common_config_snippet,
                crate::commands::config::update_toml_common_config_snippet,
                crate::commands::config::set_common_config_snippet,
                crate::commands::config::extract_common_config_snippet,
            ]),
            "config.ts",
        );
    }

    #[test]
    fn copilot_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::copilot::copilot_start_device_flow,
                crate::commands::copilot::copilot_poll_for_auth,
                crate::commands::copilot::copilot_poll_for_account,
                crate::commands::copilot::copilot_list_accounts,
                crate::commands::copilot::copilot_remove_account,
                crate::commands::copilot::copilot_set_default_account,
                crate::commands::copilot::copilot_get_auth_status,
                crate::commands::copilot::copilot_is_authenticated,
                crate::commands::copilot::copilot_logout,
                crate::commands::copilot::copilot_get_token,
                crate::commands::copilot::copilot_get_token_for_account,
                crate::commands::copilot::copilot_get_models,
                crate::commands::copilot::copilot_get_models_for_account,
                crate::commands::copilot::copilot_get_usage,
                crate::commands::copilot::copilot_get_usage_for_account,
            ]),
            "copilot.ts",
        );
    }

    #[test]
    fn deeplink_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::deeplink::parse_deeplink,
                crate::commands::deeplink::merge_deeplink_config,
                crate::commands::deeplink::import_from_deeplink,
                crate::commands::deeplink::import_from_deeplink_unified,
            ]),
            "deeplink.ts",
        );
    }

    #[test]
    fn env_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::env::check_env_conflicts,
                crate::commands::env::delete_env_vars,
                crate::commands::env::restore_env_backup,
            ]),
            "env.ts",
        );
    }

    #[test]
    fn failover_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::failover::get_failover_queue,
                crate::commands::failover::get_available_providers_for_failover,
                crate::commands::failover::add_to_failover_queue,
                crate::commands::failover::remove_from_failover_queue,
                crate::commands::failover::get_auto_failover_enabled,
                crate::commands::failover::set_auto_failover_enabled,
                crate::commands::failover::get_routing_strategy,
                crate::commands::failover::set_routing_strategy,
                crate::commands::failover::get_rate_limit_cooldowns,
                crate::commands::failover::set_provider_routing_weight,
            ]),
            "failover.ts",
        );
    }

    #[test]
    fn global_proxy_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::global_proxy::get_global_proxy_url,
                crate::commands::global_proxy::set_global_proxy_url,
                crate::commands::global_proxy::test_proxy_url,
                crate::commands::global_proxy::get_upstream_proxy_status,
                crate::commands::global_proxy::scan_local_proxies,
            ]),
            "global_proxy.ts",
        );
    }

    #[test]
    fn hermes_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::hermes::import_hermes_providers_from_live,
                crate::commands::hermes::get_hermes_live_provider_ids,
                crate::commands::hermes::get_hermes_live_provider,
                crate::commands::hermes::get_hermes_model_config,
                crate::commands::hermes::get_hermes_memory,
                crate::commands::hermes::set_hermes_memory,
                crate::commands::hermes::get_hermes_memory_limits,
                crate::commands::hermes::set_hermes_memory_enabled,
                crate::commands::hermes::open_hermes_web_ui,
                crate::commands::hermes::launch_hermes_dashboard,
            ]),
            "hermes.ts",
        );
    }

    #[test]
    fn import_export_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::import_export::export_config_to_file,
                crate::commands::import_export::import_config_from_file,
                crate::commands::import_export::sync_current_providers_live,
                crate::commands::import_export::save_file_dialog,
                crate::commands::import_export::open_file_dialog,
                crate::commands::import_export::open_zip_file_dialog,
                crate::commands::import_export::get_storage_stats,
                crate::commands::import_export::run_storage_maintenance,
                crate::commands::import_export::compact_database,
                crate::commands::import_export::get_secret_storage_status,
                crate::commands::import_export::migrate_secrets_to_keychain,
                crate::commands::import_export::restore_secrets_from_keychain,
                crate::commands::import_export::scrub_backup_secrets,
                crate::commands::import_export::create_db_backup,
                crate::commands::import_export::list_db_backups,
                crate::commands::import_export::list_codex_migration_backups,
                crate::commands::import_export::delete_codex_migration_backup,
                crate::commands::import_export::restore_db_backup,
                crate::commands::import_export::rename_db_backup,
                crate::commands::import_export::delete_db_backup,
                crate::commands::import_export::set_db_backup_meta,
                crate::commands::import_export::get_content_summary,
            ]),
            "import_export.ts",
        );
    }

    #[test]
    fn lightweight_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::lightweight::enter_lightweight_mode,
                crate::commands::lightweight::exit_lightweight_mode,
                crate::commands::lightweight::is_lightweight_mode,
            ]),
            "lightweight.ts",
        );
    }

    #[test]
    fn mcp_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::mcp::get_claude_mcp_status,
                crate::commands::mcp::read_claude_mcp_config,
                crate::commands::mcp::upsert_claude_mcp_server,
                crate::commands::mcp::delete_claude_mcp_server,
                crate::commands::mcp::validate_mcp_command,
                crate::commands::mcp::get_mcp_config,
                crate::commands::mcp::upsert_mcp_server_in_config,
                crate::commands::mcp::delete_mcp_server_in_config,
                crate::commands::mcp::set_mcp_enabled,
                crate::commands::mcp::get_mcp_servers,
                crate::commands::mcp::upsert_mcp_server,
                crate::commands::mcp::delete_mcp_server,
                crate::commands::mcp::toggle_mcp_app,
                crate::commands::mcp::import_mcp_from_apps,
                crate::commands::mcp::get_mcp_import_conflicts,
                crate::commands::mcp::list_mcp_shared_secrets,
                crate::commands::mcp::set_mcp_shared_secret,
                crate::commands::mcp::delete_mcp_shared_secret,
                crate::commands::mcp::check_mcp_server_health,
                crate::commands::mcp::search_mcp_registry,
            ]),
            "mcp.ts",
        );
    }

    #[test]
    fn doctor_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::doctor::run_doctor,
                crate::commands::doctor::apply_doctor_fix,
                crate::commands::doctor::read_app_log,
                crate::commands::doctor::export_diagnostics_bundle,
                crate::commands::doctor::get_crash_report,
                crate::commands::doctor::set_tray_health,
            ]),
            "doctor.ts",
        );
    }

    #[test]
    fn misc_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::misc::open_external,
                crate::commands::misc::get_app_capabilities,
                crate::commands::misc::copy_text_to_clipboard,
                crate::commands::misc::check_for_updates,
                crate::commands::misc::is_portable_mode,
                crate::commands::misc::get_init_error,
                crate::commands::misc::get_migration_result,
                crate::commands::misc::get_skills_migration_result,
                crate::commands::misc::get_tool_versions,
                crate::commands::misc::run_tool_lifecycle_action,
                crate::commands::misc::cancel_tool_lifecycle_action,
                crate::commands::misc::probe_tool_installations,
                crate::commands::misc::open_provider_terminal,
                crate::commands::misc::set_window_theme,
                crate::commands::misc::take_last_crash,
            ]),
            "misc.ts",
        );
    }

    #[test]
    fn model_fetch_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::model_fetch::fetch_models_for_config,
            ]),
            "model_fetch.ts",
        );
    }

    #[test]
    fn omo_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::omo::read_omo_local_file,
                crate::commands::omo::get_current_omo_provider_id,
                crate::commands::omo::disable_current_omo,
                crate::commands::omo::read_omo_slim_local_file,
                crate::commands::omo::get_current_omo_slim_provider_id,
                crate::commands::omo::disable_current_omo_slim,
            ]),
            "omo.ts",
        );
    }

    #[test]
    fn openclaw_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::openclaw::import_openclaw_providers_from_live,
                crate::commands::openclaw::get_openclaw_live_provider_ids,
                crate::commands::openclaw::get_openclaw_live_provider,
                crate::commands::openclaw::scan_openclaw_config_health,
                crate::commands::openclaw::get_openclaw_default_model,
                crate::commands::openclaw::set_openclaw_default_model,
                crate::commands::openclaw::get_openclaw_model_catalog,
                crate::commands::openclaw::set_openclaw_model_catalog,
                crate::commands::openclaw::get_openclaw_agents_defaults,
                crate::commands::openclaw::set_openclaw_agents_defaults,
                crate::commands::openclaw::get_openclaw_env,
                crate::commands::openclaw::set_openclaw_env,
                crate::commands::openclaw::get_openclaw_tools,
                crate::commands::openclaw::set_openclaw_tools,
            ]),
            "openclaw.ts",
        );
    }

    #[test]
    fn plugin_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::plugin::get_claude_plugin_status,
                crate::commands::plugin::read_claude_plugin_config,
                crate::commands::plugin::apply_claude_plugin_config,
                crate::commands::plugin::is_claude_plugin_applied,
                crate::commands::plugin::apply_claude_onboarding_skip,
                crate::commands::plugin::clear_claude_onboarding_skip,
            ]),
            "plugin.ts",
        );
    }

    #[test]
    fn prompt_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::prompt::get_prompts,
                crate::commands::prompt::upsert_prompt,
                crate::commands::prompt::delete_prompt,
                crate::commands::prompt::enable_prompt,
                crate::commands::prompt::import_prompt_from_file,
                crate::commands::prompt::get_current_prompt_file_content,
                crate::commands::prompt::render_prompt_preview,
                crate::commands::prompt::export_prompt_to_project,
            ]),
            "prompt.ts",
        );
    }

    #[test]
    fn provider_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::provider::get_providers,
                crate::commands::provider::get_current_provider,
                crate::commands::provider::add_provider,
                crate::commands::provider::update_provider,
                crate::commands::provider::delete_provider,
                crate::commands::provider::remove_provider_from_live_config,
                crate::commands::provider::switch_provider,
                crate::commands::provider::import_default_config,
                crate::commands::provider::get_claude_desktop_status,
                crate::commands::provider::get_claude_desktop_default_routes,
                crate::commands::provider::import_claude_desktop_providers_from_claude,
                crate::commands::provider::ensure_claude_desktop_official_provider,
                crate::commands::provider::ensure_codex_official_provider,
                crate::commands::provider::queryProviderUsage,
                crate::commands::provider::testUsageScript,
                crate::commands::provider::read_live_provider_settings,
                crate::commands::provider::test_api_endpoints,
                crate::commands::provider::get_custom_endpoints,
                crate::commands::provider::add_custom_endpoint,
                crate::commands::provider::remove_custom_endpoint,
                crate::commands::provider::update_endpoint_last_used,
                crate::commands::provider::update_providers_sort_order,
                crate::commands::provider::get_universal_providers,
                crate::commands::provider::get_universal_provider,
                crate::commands::provider::upsert_universal_provider,
                crate::commands::provider::delete_universal_provider,
                crate::commands::provider::sync_universal_provider,
                crate::commands::provider::import_opencode_providers_from_live,
                crate::commands::provider::get_opencode_live_provider_ids,
            ]),
            "provider.ts",
        );
    }

    #[test]
    fn reachability_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::reachability::check_provider_reachability,
                crate::commands::reachability::check_all_providers_reachability,
                crate::commands::reachability::get_reachability_config,
                crate::commands::reachability::save_reachability_config,
            ]),
            "reachability.ts",
        );
    }

    #[test]
    fn s3_sync_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::s3_sync::s3_test_connection,
                crate::commands::s3_sync::s3_sync_upload,
                crate::commands::s3_sync::s3_sync_download,
                crate::commands::s3_sync::s3_sync_save_settings,
                crate::commands::s3_sync::s3_sync_fetch_remote_info,
            ]),
            "s3_sync.ts",
        );
    }

    #[test]
    fn settings_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::settings::patch_settings,
                crate::commands::settings::get_settings,
                crate::commands::settings::save_settings,
                crate::commands::settings::has_codex_unify_history_backup,
                crate::commands::settings::restore_codex_unified_history,
                crate::commands::settings::restart_app,
                crate::commands::settings::check_for_update,
                crate::commands::settings::install_update_and_restart,
                crate::commands::settings::check_app_update_available,
                crate::commands::settings::get_app_config_dir_override,
                crate::commands::settings::set_app_config_dir_override,
                crate::commands::settings::copy_app_data_to_dir,
                crate::commands::settings::set_auto_launch,
                crate::commands::settings::get_auto_launch_status,
                crate::commands::settings::get_rectifier_config,
                crate::commands::settings::set_rectifier_config,
                crate::commands::settings::get_optimizer_config,
                crate::commands::settings::set_optimizer_config,
                crate::commands::settings::get_copilot_optimizer_config,
                crate::commands::settings::set_copilot_optimizer_config,
                crate::commands::settings::get_log_config,
                crate::commands::settings::set_log_config,
            ]),
            "settings.ts",
        );
    }

    #[test]
    fn skill_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::skill::get_installed_skills,
                crate::commands::skill::get_skill_backups,
                crate::commands::skill::delete_skill_backup,
                crate::commands::skill::install_skill_unified,
                crate::commands::skill::uninstall_skill_unified,
                crate::commands::skill::restore_skill_backup,
                crate::commands::skill::toggle_skill_app,
                crate::commands::skill::scan_unmanaged_skills,
                crate::commands::skill::import_skills_from_apps,
                crate::commands::skill::discover_available_skills,
                crate::commands::skill::check_skill_updates,
                crate::commands::skill::update_skill,
                crate::commands::skill::set_skill_pin,
                crate::commands::skill::get_skill_changelog,
                crate::commands::skill::get_skill_auto_check_updates,
                crate::commands::skill::set_skill_auto_check_updates,
                crate::commands::skill::get_skill_github_token_status,
                crate::commands::skill::set_skill_github_token,
                crate::commands::skill::migrate_skill_storage,
                crate::commands::skill::search_skills_sh,
                crate::commands::skill::get_skills,
                crate::commands::skill::get_skills_for_app,
                crate::commands::skill::install_skill,
                crate::commands::skill::install_skill_for_app,
                crate::commands::skill::uninstall_skill,
                crate::commands::skill::uninstall_skill_for_app,
                crate::commands::skill::get_skill_repos,
                crate::commands::skill::add_skill_repo,
                crate::commands::skill::remove_skill_repo,
                crate::commands::skill::install_skills_from_zip,
            ]),
            "skill.ts",
        );
    }

    #[test]
    fn subscription_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::subscription::get_subscription_quota,
            ]),
            "subscription.ts",
        );
    }

    #[test]
    fn usage_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::usage::get_usage_summary,
                crate::commands::usage::get_usage_summary_by_app,
                crate::commands::usage::get_usage_trends,
                crate::commands::usage::get_provider_stats,
                crate::commands::usage::get_model_stats,
                crate::commands::usage::get_request_logs,
                crate::commands::usage::get_request_detail,
                crate::commands::usage::get_model_pricing,
                crate::commands::usage::update_model_pricing,
                crate::commands::usage::reprice_model_history,
                crate::commands::usage::get_rollup_timezone_info,
                crate::commands::usage::check_provider_limits,
                crate::commands::usage::delete_model_pricing,
                crate::commands::usage::sync_session_usage,
                crate::commands::usage::get_usage_data_sources,
            ]),
            "usage.ts",
        );
    }

    #[test]
    fn usage_insights_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::usage_insights::export_usage_data,
                crate::commands::usage_insights::get_project_stats,
                crate::commands::usage_insights::get_month_forecast,
                crate::commands::usage_insights::get_whatif_repricing,
                crate::commands::usage_insights::get_fx_config,
                crate::commands::usage_insights::save_fx_config,
                crate::commands::usage_insights::refresh_fx_rates,
                crate::commands::usage_insights::get_usage_data_quality,
                crate::commands::usage_insights::get_quota_windows,
            ]),
            "usage_insights.ts",
        );
    }

    #[test]
    fn sync_remote_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::sync_remote::sync_check_conflict,
                crate::commands::sync_remote::sync_list_remote_snapshots,
                crate::commands::sync_remote::sync_restore_remote_snapshot,
                crate::commands::sync_remote::get_cross_device_usage,
                crate::commands::sync_remote::sync_refresh_remote_usage,
            ]),
            "sync_remote.ts",
        );
    }

    #[test]
    fn webdav_sync_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::webdav_sync::webdav_test_connection,
                crate::commands::webdav_sync::webdav_sync_upload,
                crate::commands::webdav_sync::webdav_sync_download,
                crate::commands::webdav_sync::webdav_sync_save_settings,
                crate::commands::webdav_sync::webdav_sync_fetch_remote_info,
            ]),
            "webdav_sync.ts",
        );
    }

    #[test]
    fn workspace_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::workspace::list_daily_memory_files,
                crate::commands::workspace::read_daily_memory_file,
                crate::commands::workspace::write_daily_memory_file,
                crate::commands::workspace::search_daily_memory_files,
                crate::commands::workspace::delete_daily_memory_file,
                crate::commands::workspace::read_workspace_file,
                crate::commands::workspace::write_workspace_file,
                crate::commands::workspace::open_workspace_directory,
            ]),
            "workspace.ts",
        );
    }

    #[test]
    fn proxy_commands_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::proxy::get_proxy_access_token,
                crate::commands::proxy::rotate_proxy_access_token,
                crate::commands::proxy::start_proxy_server,
                crate::commands::proxy::stop_proxy_server,
                crate::commands::proxy::stop_proxy_with_restore,
                crate::commands::proxy::get_proxy_takeover_status,
                crate::commands::proxy::set_proxy_takeover_for_app,
                crate::commands::proxy::get_proxy_status,
                crate::commands::proxy::get_proxy_config,
                crate::commands::proxy::update_proxy_config,
                crate::commands::proxy::get_global_proxy_config,
                crate::commands::proxy::update_global_proxy_config,
                crate::commands::proxy::get_proxy_config_for_app,
                crate::commands::proxy::update_proxy_config_for_app,
                crate::commands::proxy::get_default_cost_multiplier,
                crate::commands::proxy::set_default_cost_multiplier,
                crate::commands::proxy::get_pricing_model_source,
                crate::commands::proxy::set_pricing_model_source,
                crate::commands::proxy::is_proxy_running,
                crate::commands::proxy::is_live_takeover_active,
                crate::commands::proxy::switch_proxy_provider,
                crate::commands::proxy::get_provider_health,
                crate::commands::proxy::reset_circuit_breaker,
                crate::commands::proxy::get_circuit_breaker_config,
                crate::commands::proxy::update_circuit_breaker_config,
                crate::commands::proxy::get_circuit_breaker_stats,
            ]),
            "proxy.ts",
        );
    }

    #[test]
    fn live_config_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::live_config::preview_provider_switch,
                crate::commands::live_config::check_live_external_edits,
                crate::commands::live_config::keep_live_external_edits,
                crate::commands::live_config::import_live_external_edits,
                crate::commands::live_config::discard_live_external_edits,
                crate::commands::live_config::list_live_backups,
                crate::commands::live_config::diff_live_backup,
                crate::commands::live_config::restore_live_backup,
                crate::commands::live_config::list_activity_log,
                crate::commands::live_config::revert_activity,
            ]),
            "live_config.ts",
        );
    }

    #[test]
    fn proxy_features_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::proxy_features::validate_model_routing_rules,
                crate::commands::proxy_features::preview_model_routing,
                crate::commands::proxy_features::get_breaker_dashboard,
                crate::commands::proxy_features::clear_rate_limit_cooldown,
                crate::commands::proxy_features::get_health_probe_config,
                crate::commands::proxy_features::set_health_probe_config,
                crate::commands::proxy_features::get_health_probe_history,
                crate::commands::proxy_features::probe_provider_now,
                crate::commands::proxy_features::get_inspector_entries,
                crate::commands::proxy_features::clear_inspector_entries,
                crate::commands::proxy_features::replay_inspector_entry,
            ]),
            "proxy_features.ts",
        );
    }

    #[test]
    fn app_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![crate::update_tray_menu]),
            "app.ts",
        );
    }

    #[test]
    fn provider_settings_types_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new()
                .typ::<crate::provider::ClaudeSettingsShape>()
                .typ::<crate::provider::CodexSettingsShape>()
                .typ::<crate::provider::GeminiSettingsShape>()
                .typ::<crate::provider::GrokBuildSettingsShape>()
                .typ::<crate::provider::OpenCodeProviderConfig>()
                .typ::<crate::provider::OpenClawProviderConfigShape>()
                .typ::<crate::provider::HermesSettingsShape>(),
            "provider_settings.ts",
        );
    }
}
