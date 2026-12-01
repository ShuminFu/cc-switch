//! Dry run for every writer (CCS-1303).
//!
//! [`preview`] runs an operation exactly as it would run for real, but
//! against an in-memory copy of the database ([`Database::preview_clone`])
//! and inside a [`crate::dry_run::capture`] overlay, so every file write is
//! recorded instead of performed and device settings are left alone. The
//! result lists the files the operation would write (with diffs, secrets
//! masked unless `reveal`) and the database rows it would add, change or
//! remove. Nothing is written: not the files, not the database, not the
//! switch history.
//!
//! [`Database::preview_clone`]: crate::database::Database

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::app_config::AppType;
use crate::database::row_diff::{self, RowChange};
use crate::error::AppError;
use crate::services::profile::{ProfileScope, ProfileService};
use crate::services::provider::{preview_file, SwitchPreviewFile};
use crate::services::provider::{ProviderService, SwitchContext};
use crate::services::switch_history::SwitchSource;
use crate::services::team_bundle::{self, BundleSelection};
use crate::settings::ProjectBindingMode;
use crate::store::AppState;

/// Switch one app to a provider.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SwitchOp {
    pub app: AppType,
    pub provider_id: String,
}

/// Apply a profile to one group, or to every captured group.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProfileApplyOp {
    pub profile_id: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub scope: Option<ProfileScope>,
}

/// Bind a project directory to a provider.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProjectBindOp {
    pub path: String,
    pub app: AppType,
    pub provider_id: String,
    pub mode: ProjectBindingMode,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub exclude_from_git: Option<bool>,
}

/// Restore a database backup.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreOp {
    pub filename: String,
}

/// Import the selection of the team bundle at `path`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TeamBundleImportOp {
    pub path: String,
    pub selection: BundleSelection,
    #[serde(default)]
    pub trust_signer: bool,
    #[serde(default)]
    pub allow_unusual_env: bool,
    /// Passphrase of an encrypted bundle (CCS-1317).
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub passphrase: Option<String>,
}

/// An operation that can be previewed.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PreviewOp {
    Switch(SwitchOp),
    ProfileApply(ProfileApplyOp),
    ProjectBind(ProjectBindOp),
    BackupRestore(BackupRestoreOp),
    TeamBundleImport(TeamBundleImportOp),
}

/// What an operation would change.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OperationPreview {
    /// Files outside cc-switch's own directory the operation would write
    /// (secrets masked unless revealed).
    pub files: Vec<SwitchPreviewFile>,
    /// Database rows it would add, change or remove (keys only).
    pub rows: Vec<RowChange>,
    pub warnings: Vec<String>,
    /// The operation would stop the proxy (a profile apply that turns
    /// takeover off).
    pub stops_proxy: bool,
}

/// Runs `op` against `state` (a preview copy) and returns its warnings and
/// whether it would stop the proxy.
fn run(state: &AppState, op: &PreviewOp) -> Result<(Vec<String>, bool), AppError> {
    match op {
        PreviewOp::Switch(op) => {
            let outcome = ProviderService::switch_with(
                state,
                op.app.clone(),
                &op.provider_id,
                &SwitchContext::new(SwitchSource::Manual),
            )?;
            Ok((outcome.warnings, false))
        }
        PreviewOp::ProfileApply(op) => match op.scope {
            Some(scope) => ProfileService::apply(state, &op.profile_id, scope),
            None => ProfileService::apply_to_all(state, &op.profile_id)
                .map(|(_, warnings, stop)| (warnings, stop)),
        },
        PreviewOp::ProjectBind(op) => {
            crate::services::project_providers::bind(
                state,
                &op.path,
                op.app.clone(),
                &op.provider_id,
                op.mode,
                op.exclude_from_git.unwrap_or(false),
            )?;
            Ok((Vec::new(), false))
        }
        PreviewOp::BackupRestore(op) => {
            state.db.restore_from_backup(&op.filename)?;
            ProviderService::sync_current_to_live(state)?;
            Ok((Vec::new(), false))
        }
        PreviewOp::TeamBundleImport(op) => {
            let signed = team_bundle::read_file(&op.path, op.passphrase.as_deref())?;
            team_bundle::import(
                state,
                &signed,
                &op.selection,
                op.trust_signer,
                op.allow_unusual_env,
            )?;
            Ok((Vec::new(), false))
        }
    }
}

/// What `op` would change, without changing anything (CCS-1303). Secrets
/// in the file texts are masked unless `reveal`.
pub fn preview(
    state: &AppState,
    op: &PreviewOp,
    reveal: bool,
) -> Result<OperationPreview, AppError> {
    let preview_state = AppState::new(Arc::new(state.db.preview_clone()?));
    let rows_before = preview_state.db.row_fingerprints()?;
    let (result, writes) = crate::dry_run::capture(|| run(&preview_state, op));
    let (warnings, stops_proxy) = result?;
    let rows_after = preview_state.db.row_fingerprints()?;

    // cc-switch's own bookkeeping (backups, injection records) is not part
    // of what the client apps see.
    let own_dir = crate::config::get_app_config_dir();
    if !reveal {
        crate::auth::redact::refresh_known_secrets(&state.db);
    }
    let files = writes
        .into_iter()
        .filter(|w| !w.path.starts_with(&own_dir))
        .map(|w| {
            let mut file = preview_file(w.path, w.content);
            if !reveal {
                file.redact_secrets();
            }
            file
        })
        .collect();
    Ok(OperationPreview {
        files,
        rows: row_diff::diff(&rows_before, &rows_after),
        warnings,
        stops_proxy,
    })
}

#[cfg(test)]
#[path = "operation_preview_tests.rs"]
mod tests;
