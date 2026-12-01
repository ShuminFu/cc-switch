//! Hermes Agent (additive mode).
//!
//! Everything app-specific about Hermes that generic code needs is here: the
//! registry entry and its `AppLive` / `AdditiveLive` implementations (the
//! config file format itself lives in `hermes_config.rs`).

use serde_json::Value;

use super::{SessionHooks, SqliteSessionHooks, 
    skills_dir_with_override, str_at, ApiFamily, AppEntry, AppType, ProxyProfile, TerminalEnv,
    DoctorProfile,
};
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::app_registry::{LivePaths, McpProjection};
use crate::services::provider::live::registry::AppLive;
use crate::services::provider::live::{self, AdditiveLive};
use crate::services::stream_check::StreamCheckService;

pub(crate) static ENTRY: AppEntry = AppEntry {
    app: AppType::Hermes,
    id: "hermes",
    display_name: "Hermes",
    parse_aliases: &[],
    // Hidden until the user enables it.
    visible_by_default: false,
    legacy_snippet: true,
    legacy_common_config_usage: false,
    syncs_common_config_from_live: false,
    live: &HermesLive,
    takeover: None,
    additive: Some(&HermesLive),
    mcp: Some(McpProjection {
        sync_server: crate::mcp::sync_single_server_to_hermes,
        remove_server: crate::mcp::remove_server_from_hermes,
        import: crate::mcp::import_from_hermes,
        apply_batch: None,
    }),
    skills: true,
    syncs_skill_files: true,
    prompt_file: Some(|| Ok(crate::hermes_config::get_hermes_dir().join("AGENTS.md"))),
    paths: || {
        Ok(LivePaths {
            dir: crate::hermes_config::get_hermes_dir(),
            files: vec![crate::hermes_config::get_hermes_config_path()],
        })
    },
    skills_dir: || {
        skills_dir_with_override(
            crate::settings::get_hermes_override_dir(),
            crate::hermes_config::get_hermes_dir().join("skills"),
        )
    },
    base_url: StreamCheckService::hermes_base_url,
    usage_credentials,
    proxy: ProxyProfile::new(ApiFamily::OpenAi),
    deeplink_settings: crate::deeplink::provider::build_hermes_settings,
    deeplink_meta: None,
    terminal_env: TerminalEnv::NONE,
    tray: None,
    doctor: DoctorProfile::DEFAULT,
    sessions: Some(SessionHooks {
        scan: crate::session_manager::providers::hermes::scan_sessions,
        roots: || vec![crate::hermes_config::get_hermes_dir().join("sessions")],
        load_messages: crate::session_manager::providers::hermes::load_messages,
        delete: crate::session_manager::providers::hermes::delete_session,
        sqlite: Some(SqliteSessionHooks {
            load_messages: crate::session_manager::providers::hermes::load_messages_sqlite,
            delete: crate::session_manager::providers::hermes::delete_session_sqlite,
            db_path: crate::session_manager::providers::hermes::get_hermes_db_path,
        }),
    }),
    subscription_quota: None,
    env_conflict_keywords: &[],
    deeplink_merge: Some(crate::deeplink::provider::merge_additive_config),
};

/// Hermes (config.yaml) flattens credentials at the top level, snake_case.
fn usage_credentials(settings: &Value) -> (String, String) {
    (
        str_at(settings.get("base_url")),
        str_at(settings.get("api_key")),
    )
}

pub(crate) struct HermesLive;

impl AdditiveLive for HermesLive {
    fn app(&self) -> AppType {
        AppType::Hermes
    }
    fn live_provider_ids(&self) -> Result<Vec<String>, AppError> {
        Ok(crate::hermes_config::get_providers()?
            .keys()
            .cloned()
            .collect())
    }
    fn remove_provider(&self, provider_id: &str) -> Result<(), AppError> {
        live::remove_hermes_provider_from_live(provider_id)
    }
    fn write_provider(&self, provider: &Provider) -> Result<(), AppError> {
        live::write_hermes_provider_live(provider)
    }
    fn read_live_settings(&self) -> Result<Value, AppError> {
        live::read_hermes_live_settings()
    }
}

impl AppLive for HermesLive {
    fn app(&self) -> AppType {
        AppType::Hermes
    }

    /// Hermes is additive, so "switching" doesn't overwrite a live config
    /// file — we instead update the top-level `model:` section to point at
    /// this provider's first declared model. Without this, clicking "switch"
    /// would only shuffle entries in custom_providers[] while Hermes keeps
    /// using whatever `model.provider` was set before.
    fn after_switch(&self, provider: &Provider, warnings: &mut Vec<String>) {
        if let Err(e) =
            crate::hermes_config::apply_switch_defaults(&provider.id, &provider.settings_config)
        {
            log::warn!(
                "Failed to update Hermes model defaults after switching to '{}': {e}",
                provider.id
            );
            warnings.push(format!("hermes_model_defaults_failed:{}", provider.id));
        }
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        // Hermes: accept any JSON object for now
        if !provider.settings_config.is_object() {
            return Err(AppError::localized(
                "provider.hermes.settings.not_object",
                crate::tr!("provider.hermesSettingsNotObject"),
            ));
        }
        Ok(())
    }

    fn write_snapshot(&self, provider: &Provider) -> Result<(), AppError> {
        self.write_provider(provider)
    }

    fn read_settings(&self) -> Result<Value, AppError> {
        AdditiveLive::read_live_settings(self)
    }

    fn read_import_settings(&self) -> Result<Value, AppError> {
        unreachable!("additive mode apps are handled by early return")
    }
}
