//! Commands for the N3 team & sync tickets: merge sync and conflicts
//! (TS-01), background sync preferences (TS-02), team bundles (TS-03), git
//! export (TS-04), devices and passphrase rotation (TS-05), scheduled
//! backups (TS-06) and key rotation (TS-07).

use std::collections::HashMap;
use std::path::PathBuf;

use tauri::State;

use crate::error::AppError;
use crate::services::git_export::{self, GitExportResult, GitExportSettings, GitImportResult};
use crate::services::key_rotation::{self, KeyRotationResult, KeyUsage};
use crate::services::scheduled_backup::{self, ScheduledBackupEntry, ScheduledBackupSettings};
use crate::services::sync_local::{self, SyncPreferences};
use crate::services::sync_merge::{self, ConflictSide, SyncDevice, SyncOutcome};
use crate::services::sync_transport;
use crate::services::team_bundle::{self, BundleApplyResult, BundlePreview, TeamSubscription};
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

fn not_configured() -> AppError {
    AppError::coded(
        "sync.not_configured",
        "Cloud sync is not configured or not enabled.",
        serde_json::json!({}),
    )
}

fn device_name() -> String {
    crate::services::sync_protocol::detect_system_device_name()
        .unwrap_or_else(|| "Unknown Device".to_string())
}

fn save_sync_passphrase(passphrase: &str) -> Result<(), AppError> {
    let mut settings = crate::settings::get_settings();
    settings.sync_passphrase = Some(passphrase.to_string());
    crate::settings::update_settings(settings)
}

// ---- TS-01 / TS-02 -------------------------------------------------------------

#[tauri::command]
pub async fn get_sync_preferences() -> Result<SyncPreferences, AppError> {
    Ok(sync_local::preferences())
}

#[tauri::command]
pub async fn set_sync_preferences(prefs: SyncPreferences) -> Result<SyncPreferences, AppError> {
    sync_local::set_preferences(&prefs)
}

/// Merge-sync with the configured WebDAV/S3 remote. `resolutions` answers
/// the conflicts of a previous run (record key → side).
#[tauri::command]
pub async fn sync_now(
    state: State<'_, AppState>,
    resolutions: Option<HashMap<String, ConflictSide>>,
) -> Result<SyncOutcome, AppError> {
    let db = state.db.clone();
    let resolutions = resolutions.unwrap_or_default();
    let _w = crate::services::webdav_auto_sync::AutoSyncSuppressionGuard::new();
    let _s = crate::services::s3_auto_sync::AutoSyncSuppressionGuard::new();
    sync_merge::run_active(&db, &resolutions, "manual", false).await
}

/// Records changed locally since the last successful sync.
#[tauri::command]
pub async fn get_unsynced_change_count(state: State<'_, AppState>) -> Result<u32, AppError> {
    blocking(state.inner(), |s| {
        crate::services::sync_records::unsynced_changes(&s.db, &sync_local::device_id())
            .map(|n| n as u32)
    })
    .await
}

// ---- TS-05 ---------------------------------------------------------------------

#[tauri::command]
pub async fn list_sync_devices() -> Result<Vec<SyncDevice>, AppError> {
    let active = sync_transport::active().ok_or_else(not_configured)?;
    sync_merge::list_devices(active.transport.as_ref(), &sync_local::device_id()).await
}

/// Change the sync passphrase and re-encrypt the remote snapshot with it.
/// Devices that still use the old passphrase are asked for the new one.
#[tauri::command]
pub async fn rotate_sync_passphrase(new_passphrase: String) -> Result<(), AppError> {
    let active = sync_transport::active().ok_or_else(not_configured)?;
    let _guard = sync_transport::mutex_for(active.kind).lock().await;
    let local = sync_local::load();
    let old = crate::settings::get_sync_passphrase();
    let (mark, hash) = sync_merge::rotate_passphrase(
        active.transport.as_ref(),
        old.as_deref(),
        &new_passphrase,
        &local.device_id,
        &device_name(),
        local.known_passphrase_rotation.as_deref(),
    )
    .await?;
    save_sync_passphrase(&new_passphrase)?;
    sync_local::update(|c| c.known_passphrase_rotation = Some(mark))?;
    if let Some(hash) = hash {
        sync_transport::persist_success(active.kind, hash, None)?;
    }
    Ok(())
}

/// Enter the passphrase another device rotated to.
#[tauri::command]
pub async fn accept_sync_passphrase(passphrase: String) -> Result<(), AppError> {
    let active = sync_transport::active().ok_or_else(not_configured)?;
    let remote = sync_merge::fetch_manifest(active.transport.as_ref()).await?;
    // Check the passphrase against the remote before saving it.
    if let Some(remote) = &remote {
        sync_merge::download_artifact(
            active.transport.as_ref(),
            &remote.manifest,
            crate::services::sync_protocol::REMOTE_DB_SQL,
            Some(&passphrase),
            None,
        )
        .await?;
    }
    let mark = sync_merge::remote_rotation_mark(active.transport.as_ref()).await?;
    save_sync_passphrase(&passphrase)?;
    sync_local::update(|c| c.known_passphrase_rotation = mark)?;
    Ok(())
}

// ---- TS-03 ---------------------------------------------------------------------

#[tauri::command]
pub async fn list_team_subscriptions(
    state: State<'_, AppState>,
) -> Result<Vec<TeamSubscription>, AppError> {
    blocking(state.inner(), team_bundle::list_subscriptions).await
}

#[tauri::command]
pub async fn subscribe_team_bundle(
    state: State<'_, AppState>,
    name: String,
    url: String,
    public_key: String,
) -> Result<TeamSubscription, AppError> {
    blocking(state.inner(), move |s| {
        team_bundle::subscribe(s, &name, &url, &public_key)
    })
    .await
}

#[tauri::command]
pub async fn unsubscribe_team_bundle(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    blocking(state.inner(), move |s| team_bundle::unsubscribe(s, &id)).await
}

fn sub_by_id(state: &AppState, id: &str) -> Result<TeamSubscription, AppError> {
    team_bundle::list_subscriptions(state)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| {
            AppError::coded(
                "team.subscription_not_found",
                "Team subscription not found.",
                serde_json::json!({}),
            )
        })
}

/// Download + verify the bundle and diff it against local state.
#[tauri::command]
pub async fn preview_team_bundle(
    state: State<'_, AppState>,
    id: String,
) -> Result<BundlePreview, AppError> {
    let sub = sub_by_id(state.inner(), &id)?;
    let bundle = team_bundle::fetch_bundle(&sub).await?;
    blocking(state.inner(), move |s| team_bundle::diff(s, &sub, &bundle)).await
}

#[tauri::command]
pub async fn apply_team_bundle(
    state: State<'_, AppState>,
    id: String,
    bundle_version: u64,
    selected: Vec<String>,
    secrets: Option<HashMap<String, HashMap<String, String>>>,
    overrides: Option<Vec<String>>,
) -> Result<BundleApplyResult, AppError> {
    let sub = sub_by_id(state.inner(), &id)?;
    let bundle = team_bundle::fetch_bundle(&sub).await?;
    if bundle.bundle_version != bundle_version {
        return Err(AppError::coded(
            "team.bundle_changed",
            "The team bundle changed after the preview; check it again.",
            serde_json::json!({}),
        ));
    }
    let secrets = secrets.unwrap_or_default();
    blocking(state.inner(), move |s| {
        team_bundle::apply(s, &id, &bundle, &selected, &secrets, overrides)
    })
    .await
}

/// Write an unsigned bundle of local items (secrets removed) for signing.
#[tauri::command]
pub async fn export_team_bundle(
    state: State<'_, AppState>,
    team: String,
    bundle_version: u64,
    path: String,
) -> Result<(), AppError> {
    blocking(state.inner(), move |s| {
        let text = team_bundle::export_bundle(s, &team, bundle_version, None)?;
        crate::config::atomic_write(&PathBuf::from(path), text.as_bytes())
    })
    .await
}

// ---- TS-04 ---------------------------------------------------------------------

#[tauri::command]
pub async fn get_git_export_settings() -> Result<GitExportSettings, AppError> {
    tauri::async_runtime::spawn_blocking(git_export::settings)
        .await
        .map_err(|e| AppError::Message(e.to_string()))
}

#[tauri::command]
pub async fn set_git_export_settings(
    enabled: bool,
    repo_path: String,
) -> Result<GitExportSettings, AppError> {
    tauri::async_runtime::spawn_blocking(move || git_export::set_settings(enabled, repo_path))
        .await
        .map_err(|e| AppError::Message(e.to_string()))?
}

#[tauri::command]
pub async fn run_git_export(state: State<'_, AppState>) -> Result<GitExportResult, AppError> {
    blocking(state.inner(), |s| git_export::export_configured(&s.db)).await
}

#[tauri::command]
pub async fn import_git_config(
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<GitImportResult, AppError> {
    let result = blocking(state.inner(), move |s| {
        let root = path
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| sync_local::load().git_export.repo_path);
        git_export::import_from(&s.db, std::path::Path::new(&root))
    })
    .await?;
    if result.imported > 0 {
        let db = state.db.clone();
        let _ =
            tauri::async_runtime::spawn_blocking(move || sync_merge::post_apply_sync(&db)).await;
    }
    Ok(result)
}

// ---- TS-06 ---------------------------------------------------------------------

#[tauri::command]
pub async fn get_scheduled_backup_settings() -> Result<ScheduledBackupSettings, AppError> {
    Ok(scheduled_backup::settings())
}

#[tauri::command]
pub async fn set_scheduled_backup_settings(
    enabled: bool,
    folder: String,
    interval_hours: u32,
    retain: u32,
    passphrase: Option<String>,
) -> Result<ScheduledBackupSettings, AppError> {
    scheduled_backup::set_settings(enabled, folder, interval_hours, retain, passphrase)
}

#[tauri::command]
pub async fn run_scheduled_backup(
    state: State<'_, AppState>,
) -> Result<ScheduledBackupEntry, AppError> {
    blocking(state.inner(), |s| scheduled_backup::backup_now(&s.db)).await
}

#[tauri::command]
pub async fn list_scheduled_backups() -> Result<Vec<ScheduledBackupEntry>, AppError> {
    let folder = sync_local::load().scheduled_backup.folder;
    Ok(scheduled_backup::list_backups(std::path::Path::new(
        &folder,
    )))
}

#[tauri::command]
pub async fn restore_scheduled_backup(
    state: State<'_, AppState>,
    file_name: String,
) -> Result<String, AppError> {
    let id = blocking(state.inner(), move |s| {
        scheduled_backup::restore_configured(&s.db, &file_name)
    })
    .await?;
    let db = state.db.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || sync_merge::post_apply_sync(&db)).await;
    Ok(id)
}

// ---- TS-07 ---------------------------------------------------------------------

#[tauri::command]
pub async fn list_api_key_usages(state: State<'_, AppState>) -> Result<Vec<KeyUsage>, AppError> {
    blocking(state.inner(), key_rotation::list_key_usages).await
}

#[tauri::command]
pub async fn rotate_api_key(
    state: State<'_, AppState>,
    key_hash: String,
    new_key: String,
    dry_run: bool,
) -> Result<KeyRotationResult, AppError> {
    blocking(state.inner(), move |s| {
        key_rotation::rotate_key(s, &key_hash, &new_key, dry_run)
    })
    .await
}
