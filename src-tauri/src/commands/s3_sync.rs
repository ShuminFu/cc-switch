//! S3 sync commands: thin wrappers over the transport-generic
//! implementation in [`super::sync_backend`] (CCS-609).
#![allow(non_snake_case)]

use serde_json::Value;
use tauri::State;

use super::sync_backend;
use crate::services::sync_backend::S3Backend;
use crate::settings::S3SyncSettings;
use crate::store::AppState;

#[tauri::command]
pub async fn s3_test_connection(
    settings: S3SyncSettings,
    #[allow(non_snake_case)] preserveEmptyPassword: Option<bool>,
) -> Result<Value, String> {
    sync_backend::test_connection::<S3Backend>(settings, preserveEmptyPassword).await
}

#[tauri::command]
pub async fn s3_sync_upload(
    state: State<'_, AppState>,
    force: Option<bool>,
    reinitialize: Option<bool>,
) -> Result<Value, String> {
    sync_backend::upload::<S3Backend>(state.inner(), force, reinitialize).await
}

#[tauri::command]
pub async fn s3_sync_download(state: State<'_, AppState>) -> Result<Value, String> {
    sync_backend::download::<S3Backend>(state.inner()).await
}

#[tauri::command]
pub async fn s3_sync_save_settings(
    settings: S3SyncSettings,
    #[allow(non_snake_case)] passwordTouched: Option<bool>,
    #[allow(non_snake_case)] plaintextOptOut: Option<bool>,
) -> Result<Value, String> {
    sync_backend::save_settings::<S3Backend>(settings, passwordTouched, plaintextOptOut).await
}

#[tauri::command]
pub async fn s3_sync_fetch_remote_info() -> Result<Value, String> {
    sync_backend::fetch_remote_info::<S3Backend>().await
}
