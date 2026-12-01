#![allow(non_snake_case)]

mod auth;
mod balance;
mod blocking;
pub(crate) use blocking::run_blocking;
mod codex_oauth;
mod codex_toml;
mod coding_plan;
mod config;
mod copilot;
mod deeplink;
mod env;
mod failover;
mod global_proxy;
mod hermes;
mod import_export;
mod mcp;
#[allow(clippy::unwrap_used, clippy::expect_used)] // QA-03 baseline (scripts/check-rust-unwraps.sh)
mod misc;
mod model_fetch;
mod omo;
mod openclaw;
mod plugin;
mod profile;
mod prompt;
mod provider;
mod proxy;
#[cfg(test)]
mod proxy_command_tests;
mod secret_status;
mod session_manager;
mod settings;
pub mod skill;
mod stream_check;
mod subscription;
mod sync_support;

mod lightweight;
mod s3_sync;
mod usage;
mod webdav_sync;
mod workspace;

pub use auth::*;
pub use balance::*;
pub use codex_oauth::*;
pub use codex_toml::*;
pub use coding_plan::*;
pub use config::*;
pub use copilot::*;
pub use deeplink::*;
pub use env::*;
pub use failover::*;
pub use global_proxy::*;
pub use hermes::*;
pub use import_export::*;
pub use mcp::*;
pub use misc::*;
pub use model_fetch::*;
pub use omo::*;
pub use openclaw::*;
pub use plugin::*;
pub use profile::*;
pub use prompt::*;
pub use provider::*;
pub use proxy::*;
pub use session_manager::*;
pub use settings::*;
pub use skill::*;
pub use stream_check::*;
pub use subscription::*;

pub use lightweight::*;
pub use s3_sync::*;
pub use usage::*;
pub use webdav_sync::*;
pub use workspace::*;

// ─── REF-06: per-domain invoke handlers ───────────────────────────────

/// A boxed invoke handler for one command domain.
pub(crate) type InvokeHandler = Box<dyn Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync>;

/// One domain's command names and the handler `tauri::generate_handler!`
/// built for exactly those commands.
pub(crate) struct DomainHandlers {
    pub(crate) names: &'static [&'static str],
    pub(crate) handler: InvokeHandler,
}

/// Pins the closure from `generate_handler!` to the app runtime so its
/// argument type is inferred.
pub(crate) fn boxed_handler<F>(f: F) -> InvokeHandler
where
    F: Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static,
{
    Box::new(f)
}

/// Build a [`DomainHandlers`] from command idents in scope at the call site.
macro_rules! domain_handlers {
    ($($cmd:ident),+ $(,)?) => {
        $crate::commands::DomainHandlers {
            names: &[$(stringify!($cmd)),+],
            handler: $crate::commands::boxed_handler(tauri::generate_handler![$($cmd),+]),
        }
    };
}
pub(crate) use domain_handlers;

/// Every domain's handlers (the tray's own command included).
pub(crate) fn all_domain_handlers() -> Vec<DomainHandlers> {
    vec![
        provider::handlers(),
        config::handlers(),
        misc::handlers(),
        settings::handlers(),
        secret_status::handlers(),
        plugin::handlers(),
        mcp::handlers(),
        subscription::handlers(),
        codex_oauth::handlers(),
        codex_toml::handlers(),
        coding_plan::handlers(),
        balance::handlers(),
        prompt::handlers(),
        profile::handlers(),
        model_fetch::handlers(),
        import_export::handlers(),
        webdav_sync::handlers(),
        s3_sync::handlers(),
        deeplink::handlers(),
        env::handlers(),
        skill::handlers(),
        proxy::handlers(),
        failover::handlers(),
        usage::handlers(),
        stream_check::handlers(),
        session_manager::handlers(),
        openclaw::handlers(),
        hermes::handlers(),
        global_proxy::handlers(),
        auth::handlers(),
        copilot::handlers(),
        omo::handlers(),
        workspace::handlers(),
        lightweight::handlers(),
        crate::bootstrap::tray::handlers(),
    ]
}

/// The app's single invoke handler: routes each IPC call to the domain that
/// registered its command name; unknown commands are rejected as before.
pub(crate) fn invoke_handler(
) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    let domains = all_domain_handlers();
    let mut index = std::collections::HashMap::new();
    for (i, domain) in domains.iter().enumerate() {
        for name in domain.names {
            let previous = index.insert(*name, i);
            debug_assert!(previous.is_none(), "command {name} registered twice");
        }
    }
    move |invoke| match index.get(invoke.message.command()) {
        Some(&i) => (domains[i].handler)(invoke),
        None => false,
    }
}

#[cfg(test)]
mod handler_tests {
    /// REF-06: the per-domain lists register every command exactly once.
    #[test]
    fn every_command_is_registered_once() {
        let domains = super::all_domain_handlers();
        let mut seen = std::collections::HashSet::new();
        for domain in &domains {
            for name in domain.names {
                assert!(seen.insert(*name), "command {name} registered twice");
            }
        }
        // FEAT-06 removed five unused commands; REF-16 added get_one_click_install_commands.
        // + take_pending_deeplink (cold-start deep links).
        // + Phase 3 batch D: save_request_log_export, get_providers_health,
        // get_secret_vault_status, check_backup_secret_references;
        // batch C: export_diagnostics (FEAT-12), preview_tool_lifecycle_command (SEC-11).
        // batch G: get_proxy_lan_tls_info, set_proxy_lan_tls_enabled (SEC-09).
        // batch E added 4 (310 before G).
        // REF-24 removed the 4 v3.6 MCP commands (get_mcp_config, set_mcp_enabled,
        // upsert_mcp_server_in_config, delete_mcp_server_in_config).
        assert_eq!(seen.len(), 308);
        for name in [
            "switch_provider",
            "get_settings",
            "update_tray_menu",
            "queryProviderUsage",
        ] {
            assert!(seen.contains(name), "{name} missing");
        }
    }
}
