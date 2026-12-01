#![allow(non_snake_case)]

mod activity;
mod agent_config;
mod apps;
mod auth;
mod balance;
mod catalog;
mod codex_oauth;
mod coding_plan;
mod collab;
mod config;
mod copilot;
mod crash_report;
mod db_integrity;
mod deeplink;
mod env;
mod failover;
mod global_proxy;
mod hermes;
mod home;
mod import_export;
mod library;
mod mcp;
mod misc;
mod model_fetch;
mod omo;
mod openclaw;
mod passthrough;
mod plugin;
mod profile;
mod project_pin;
mod prompt;
mod provider;
mod proxy;
mod proxy_tools;
mod remote_access;
mod secure_storage;
mod session_manager;
mod settings;
pub mod skill;
mod stream_check;
mod subscription;
mod sync_support;
mod team_sync;
mod trash;

mod declarative_apps;
mod lightweight;
mod local_models;
mod mcp_registry;
mod rollback;
mod s3_sync;
mod usage;
mod usage_controls;
mod ux;
mod webdav_sync;
mod workspace;

#[cfg(test)]
mod error_text_tests;

pub use activity::*;
pub use agent_config::*;
pub use apps::*;
pub use auth::*;
pub use balance::*;
pub use catalog::*;
pub use codex_oauth::*;
pub use coding_plan::*;
pub use collab::*;
pub use config::*;
pub use copilot::*;
pub use crash_report::*;
pub use db_integrity::*;
pub use declarative_apps::*;
pub use deeplink::*;
pub use env::*;
pub use failover::*;
pub use global_proxy::*;
pub use hermes::*;
pub use home::*;
pub use import_export::*;
pub use library::*;
pub use local_models::*;
pub use mcp::*;
pub use mcp_registry::*;
pub use misc::*;
pub use model_fetch::*;
pub use omo::*;
pub use openclaw::*;
pub use passthrough::*;
pub use plugin::*;
pub use profile::*;
pub use project_pin::*;
pub use prompt::*;
pub use provider::*;
pub use proxy::*;
pub use proxy_tools::*;
pub use remote_access::*;
pub use rollback::*;
pub use secure_storage::*;
pub use session_manager::*;
pub use settings::*;
pub use skill::*;
pub use stream_check::*;
pub use subscription::*;
pub use team_sync::*;
pub use trash::*;

pub use lightweight::*;
pub use s3_sync::*;
pub use usage::*;
pub use usage_controls::*;
pub use ux::*;
pub use webdav_sync::*;
pub use workspace::*;

/// QA-04: `app.invalid_type` for an app id the backend does not know.
pub(crate) fn invalid_app_error(app: &str) -> crate::error::AppError {
    crate::error::AppError::coded(
        "app.invalid_type",
        format!("Invalid app type: {app}"),
        serde_json::json!({ "app": app }),
    )
}
