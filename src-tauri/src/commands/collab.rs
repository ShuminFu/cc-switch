//! Commands for the phase-3 collaboration tickets: folder sync (CL-06),
//! team policies (CL-02), bundle update checks (CL-03), join links (CL-04)
//! and signing bundles in the app (CL-05).

use std::path::PathBuf;

use serde::Serialize;
use tauri::State;

use crate::error::AppError;
use crate::services::sync_folder::{self, FolderSyncSettings};
use crate::services::team_bundle::policy::{self, PolicyLocks, PolicyViolation};
use crate::services::team_bundle::signing::{self, TeamSigningKey};
use crate::services::team_bundle::{self, BundlePreview, TeamSubscription};
use crate::store::AppState;

async fn blocking<T, F>(state: &AppState, f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> Result<T, AppError> + Send + 'static,
{
    let state = state.clone();
    tauri::async_runtime::spawn_blocking(move || f(&state))
        .await
        .map_err(|e| AppError::Message(format!("background task failed: {e}")))?
}

async fn off_thread<T, F>(f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Message(format!("background task failed: {e}")))?
}

// ---- CL-06 ---------------------------------------------------------------------

#[tauri::command]
pub async fn get_folder_sync_settings() -> Result<FolderSyncSettings, AppError> {
    off_thread(|| Ok(sync_folder::settings())).await
}

#[tauri::command]
pub async fn set_folder_sync_settings(
    enabled: bool,
    path: String,
    auto_sync: bool,
) -> Result<FolderSyncSettings, AppError> {
    off_thread(move || sync_folder::set_settings(enabled, path, auto_sync)).await
}

// ---- CL-02 ---------------------------------------------------------------------

/// What team policies lock and where the configuration does not follow them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct TeamPolicyStatus {
    pub locks: PolicyLocks,
    pub violations: Vec<PolicyViolation>,
}

#[tauri::command]
pub async fn get_team_policy_status(
    state: State<'_, AppState>,
) -> Result<TeamPolicyStatus, AppError> {
    Ok(TeamPolicyStatus {
        locks: policy::locks(&state.db),
        violations: policy::violations(&state.db).await?,
    })
}

// ---- CL-03 ---------------------------------------------------------------------

/// Run the background update check now; returns the updated subscriptions.
#[tauri::command]
pub async fn check_team_bundle_updates(
    state: State<'_, AppState>,
) -> Result<Vec<TeamSubscription>, AppError> {
    team_bundle::updates::check_all(&state.db).await;
    blocking(state.inner(), team_bundle::list_subscriptions).await
}

// ---- CL-04 ---------------------------------------------------------------------

/// Download, verify and diff a bundle before subscribing (join link).
#[tauri::command]
pub async fn preview_team_join(
    state: State<'_, AppState>,
    url: String,
    public_key: String,
) -> Result<BundlePreview, AppError> {
    let sub = TeamSubscription {
        url: url.trim().to_string(),
        public_key: public_key.trim().to_string(),
        ..Default::default()
    };
    let bundle = team_bundle::fetch_bundle(&sub).await?;
    blocking(state.inner(), move |s| team_bundle::diff(s, &sub, &bundle)).await
}

// ---- CL-05 ---------------------------------------------------------------------

#[tauri::command]
pub async fn get_team_signing_key() -> Result<Option<TeamSigningKey>, AppError> {
    off_thread(|| Ok(signing::key_info())).await
}

#[tauri::command]
pub async fn generate_team_signing_key(
    passphrase: String,
    replace: bool,
) -> Result<TeamSigningKey, AppError> {
    off_thread(move || signing::generate(&passphrase, replace)).await
}

#[tauri::command]
pub async fn delete_team_signing_key() -> Result<(), AppError> {
    off_thread(signing::delete).await
}

/// Export local items as a bundle and sign it (`<path>.sig`). Returns the
/// signature path.
#[tauri::command]
pub async fn export_signed_team_bundle(
    state: State<'_, AppState>,
    team: String,
    bundle_version: u64,
    path: String,
    passphrase: String,
) -> Result<String, AppError> {
    blocking(state.inner(), move |s| {
        let text = team_bundle::export_bundle(s, &team, bundle_version, None)?;
        let sig = signing::write_signed(&PathBuf::from(path), &text, &passphrase)?;
        Ok(sig.to_string_lossy().to_string())
    })
    .await
}

/// Sign an existing bundle file (e.g. one with a hand-written policy).
#[tauri::command]
pub async fn sign_team_bundle_file(path: String, passphrase: String) -> Result<String, AppError> {
    off_thread(move || {
        signing::sign_file(&PathBuf::from(path), &passphrase)
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
}
