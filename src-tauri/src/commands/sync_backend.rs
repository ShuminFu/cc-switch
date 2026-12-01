//! One command implementation for every sync backend (CCS-609).
//!
//! The Tauri commands (`webdav_*`, `s3_*` in `webdav_sync.rs` / `s3_sync.rs`
//! and the snapshot commands) are thin wrappers that pick the backend.

use serde_json::{json, Value};
use tauri::State;

use crate::commands::sync_support::{
    attach_warning, post_sync_warning_from_result, run_post_import_sync_locked,
};
use crate::error::AppError;
use crate::services::sync_auto::AutoSyncSuppressionGuard;
use crate::services::sync_backend::{self, SyncBackend};
use crate::services::sync_engine::SnapshotHistoryEntry;
use crate::store::AppState;

fn require_enabled_settings<B: SyncBackend>() -> Result<B::Settings, String> {
    let settings = B::load_settings().ok_or_else(|| B::not_configured_error().to_string())?;
    if !B::enabled(&settings) {
        return Err(B::disabled_error().to_string());
    }
    Ok(settings)
}

/// An empty secret in the request means "keep the stored one" unless the
/// user explicitly cleared it.
fn resolve_secret_for_request<B: SyncBackend>(
    mut incoming: B::Settings,
    existing: Option<B::Settings>,
    preserve_empty_secret: bool,
) -> B::Settings {
    if let Some(mut existing_settings) = existing {
        if preserve_empty_secret && B::secret_mut(&mut incoming).is_empty() {
            *B::secret_mut(&mut incoming) = std::mem::take(B::secret_mut(&mut existing_settings));
        }
    }
    incoming
}

fn map_sync_result<T, F>(result: Result<T, AppError>, on_error: F) -> Result<T, String>
where
    F: FnOnce(&AppError),
{
    match result {
        Ok(value) => Ok(value),
        Err(err) => {
            on_error(&err);
            Err(err.to_string())
        }
    }
}

/// Post-download/restore sync of the live configs is best-effort: the
/// snapshot has already been applied. The caller holds every app's switch
/// lock (CCS-1017).
async fn attach_post_import_warning<B: SyncBackend>(
    state: &AppState,
    result: Value,
    operation: &str,
) -> Value {
    let warning = post_import_sync::<B>(state, operation).await;
    attach_warning(result, warning)
}

async fn post_import_sync<B: SyncBackend>(state: &AppState, operation: &str) -> Option<String> {
    let db_for_sync = state.shared_handle();
    let warning = post_sync_warning_from_result(
        tauri::async_runtime::spawn_blocking(move || run_post_import_sync_locked(db_for_sync))
            .await
            .map_err(|e| e.to_string()),
    );
    if let Some(msg) = warning.as_ref() {
        log::warn!("[{}] post-{operation} sync warning: {msg}", B::LABEL);
    }
    warning
}

/// CCS-1018: an upload that merged another device's rows re-syncs the live
/// files (under the switch locks the caller holds) and tells the UI.
pub(crate) async fn after_upload<B: SyncBackend>(state: &AppState, result: Value) -> Value {
    if !crate::services::sync_auto::upload_merged_remote(&result) {
        return result;
    }
    let warning = post_sync_warning_from_result(Ok(
        crate::services::sync_auto::resync_after_merge(state).await,
    ));
    if let Some(msg) = warning.as_ref() {
        log::warn!("[{}] post-merge sync warning: {msg}", B::LABEL);
    }
    attach_warning(result, warning)
}

pub(crate) async fn test_connection<B: SyncBackend>(
    settings: B::Settings,
    preserve_empty_secret: Option<bool>,
) -> Result<Value, String> {
    let resolved = resolve_secret_for_request::<B>(
        settings,
        B::load_settings(),
        preserve_empty_secret.unwrap_or(true),
    );
    B::check_connection(&resolved)
        .await
        .map_err(|e| e.to_string())?;
    Ok(json!({
        "success": true,
        "message": format!("{} connection ok", B::LABEL)
    }))
}

pub(crate) async fn upload<B: SyncBackend>(
    state: &AppState,
    force: Option<bool>,
    reinitialize: Option<bool>,
) -> Result<Value, String> {
    let db = state.db.clone();
    let mut settings = require_enabled_settings::<B>()?;

    // CCS-1017: an upload may merge remote rows; no switch may interleave
    // with that merge and the live re-sync after it.
    let _switch_guards = crate::services::provider::lock_all_switches(&state.proxy_service).await;
    let result = sync_backend::run_with_sync_lock(B::upload(
        &db,
        &mut settings,
        force.unwrap_or(false),
        reinitialize.unwrap_or(false),
    ))
    .await;
    let result = map_sync_result(result, |error| {
        sync_backend::persist_sync_error::<B>(&mut settings, error, "manual")
    })?;
    Ok(after_upload::<B>(state, result).await)
}

pub(crate) async fn download<B: SyncBackend>(state: &AppState) -> Result<Value, String> {
    let db = state.db.clone();
    let mut settings = require_enabled_settings::<B>()?;
    let _auto_sync_suppression = AutoSyncSuppressionGuard::new::<B>();

    // CCS-1017: every switch lock across the import and the live sync.
    let _switch_guards = crate::services::provider::lock_all_switches(&state.proxy_service).await;
    let sync_result = sync_backend::run_with_sync_lock(B::download(&db, &mut settings)).await;
    let result = map_sync_result(sync_result, |error| {
        sync_backend::persist_sync_error::<B>(&mut settings, error, "manual")
    })?;

    Ok(attach_post_import_warning::<B>(state, result, "download").await)
}

pub(crate) async fn save_settings<B: SyncBackend>(
    settings: B::Settings,
    secret_touched: Option<bool>,
    plaintext_opt_out: Option<bool>,
) -> Result<Value, String> {
    let existing = B::load_settings();
    let mut sync_settings = resolve_secret_for_request::<B>(
        settings,
        existing.clone(),
        !secret_touched.unwrap_or(false),
    );

    // Preserve server-owned fields that the frontend does not manage
    if let Some(existing_settings) = existing.as_ref() {
        *B::status_mut(&mut sync_settings) = B::status(existing_settings).clone();
    }

    B::normalize(&mut sync_settings);
    B::validate(&sync_settings).map_err(|e| e.to_string())?;
    let existing_normalized = existing.map(|mut e| {
        B::normalize(&mut e);
        e
    });
    sync_backend::check_new_remote_encryption::<B>(
        existing_normalized.as_ref(),
        &sync_settings,
        plaintext_opt_out.unwrap_or(false),
    )
    .map_err(|e| e.to_string())?;
    B::store_settings(sync_settings).map_err(|e| e.to_string())?;
    Ok(json!({ "success": true }))
}

pub(crate) async fn fetch_remote_info<B: SyncBackend>() -> Result<Value, String> {
    let settings = require_enabled_settings::<B>()?;
    let info = B::fetch_remote_info(&settings)
        .await
        .map_err(|e| e.to_string())?;
    Ok(info.unwrap_or(json!({ "empty": true })))
}

/// Remote snapshot history (CCS-302), newest first.
pub(crate) async fn list_snapshots<B: SyncBackend>() -> Result<Vec<SnapshotHistoryEntry>, String> {
    let settings = require_enabled_settings::<B>()?;
    B::list_snapshots(&settings)
        .await
        .map_err(|e| e.to_string())
}

/// Restore one of the last remote snapshots (CCS-302).
pub(crate) async fn restore_snapshot<B: SyncBackend>(
    state: State<'_, AppState>,
    snapshot_id: String,
) -> Result<Value, String> {
    let db = state.db.clone();
    let settings = require_enabled_settings::<B>()?;
    let _auto_sync_suppression = AutoSyncSuppressionGuard::new::<B>();

    // CCS-1017: every switch lock across the import and the live sync.
    let _switch_guards = crate::services::provider::lock_all_switches(&state.proxy_service).await;
    let result =
        sync_backend::run_with_sync_lock(B::restore_snapshot(&db, &settings, &snapshot_id))
            .await
            .map_err(|e| e.to_string())?;

    Ok(attach_post_import_warning::<B>(state.inner(), result, "restore").await)
}

/// The same suite runs against every backend (CCS-609 AC).
#[cfg(test)]
mod tests {
    use super::{map_sync_result, require_enabled_settings, resolve_secret_for_request};
    use crate::error::AppError;
    use crate::services::sync_backend::{
        persist_sync_error, run_with_sync_lock, S3Backend, SyncBackend, WebDavBackend,
    };
    use crate::services::sync_engine::sync_apply_lock;
    use crate::settings::{AppSettings, S3SyncSettings, WebDavSyncSettings};
    use serial_test::serial;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    /// Test fixtures of one backend.
    trait BackendFixture: SyncBackend {
        /// Fully configured settings with the given `enabled` flag and secret.
        fn configured(enabled: bool, secret: &str) -> Self::Settings;
        /// A non-secret field that identifies the configuration.
        fn identity(settings: &Self::Settings) -> String;
        fn secret(settings: &Self::Settings) -> String {
            let mut copy = settings.clone();
            Self::secret_mut(&mut copy).clone()
        }
    }

    impl BackendFixture for WebDavBackend {
        fn configured(enabled: bool, secret: &str) -> Self::Settings {
            WebDavSyncSettings {
                enabled,
                base_url: "https://dav.example.com/dav/".to_string(),
                username: "alice".to_string(),
                password: secret.to_string(),
                remote_root: "cc-switch-sync".to_string(),
                profile: "default".to_string(),
                ..WebDavSyncSettings::default()
            }
        }
        fn identity(settings: &Self::Settings) -> String {
            format!("{}|{}", settings.base_url, settings.username)
        }
    }

    impl BackendFixture for S3Backend {
        fn configured(enabled: bool, secret: &str) -> Self::Settings {
            S3SyncSettings {
                enabled,
                region: "us-east-1".to_string(),
                bucket: "my-bucket".to_string(),
                access_key_id: "AKID".to_string(),
                secret_access_key: secret.to_string(),
                remote_root: "cc-switch-sync".to_string(),
                profile: "default".to_string(),
                ..S3SyncSettings::default()
            }
        }
        fn identity(settings: &Self::Settings) -> String {
            format!(
                "{}|{}|{}",
                settings.region, settings.bucket, settings.access_key_id
            )
        }
    }

    fn use_test_home(name: &str) {
        let test_home = std::env::temp_dir().join(format!(
            "cc-switch-sync-backend-{name}-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&test_home);
        std::fs::create_dir_all(&test_home).expect("create test home");
        std::env::set_var("CC_SWITCH_TEST_HOME", &test_home);
        crate::settings::update_settings(AppSettings::default()).expect("reset settings");
    }

    async fn sync_lock_serializes_concurrent_access() {
        let guard = sync_apply_lock().lock().await;
        let acquired = Arc::new(AtomicBool::new(false));
        let acquired_bg = Arc::clone(&acquired);

        let waiter = tokio::spawn(async move {
            run_with_sync_lock(async {
                acquired_bg.store(true, Ordering::SeqCst);
                Ok::<(), AppError>(())
            })
            .await
        });

        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(!acquired.load(Ordering::SeqCst));

        drop(guard);
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("background task should complete after lock release")
            .expect("background task should not panic")
            .expect("operation should succeed");

        assert!(acquired.load(Ordering::SeqCst));
    }

    async fn map_sync_result_runs_error_handler_after_lock_release() {
        let result =
            run_with_sync_lock(async { Err::<(), AppError>(AppError::Config("boom".to_string())) })
                .await;

        let mut lock_released = false;
        let mapped = map_sync_result(result, |_| {
            lock_released = sync_apply_lock().try_lock().is_ok();
        });

        assert!(mapped.is_err());
        assert!(lock_released);
    }

    fn resolve_secret_preserves_existing_when_requested<B: BackendFixture>() {
        let resolved = resolve_secret_for_request::<B>(
            B::configured(true, ""),
            Some(B::configured(true, "SECRET")),
            true,
        );
        assert_eq!(B::secret(&resolved), "SECRET");
    }

    fn resolve_secret_allows_explicit_empty_secret<B: BackendFixture>() {
        let resolved = resolve_secret_for_request::<B>(
            B::configured(true, ""),
            Some(B::configured(true, "SECRET")),
            false,
        );
        assert!(B::secret(&resolved).is_empty());
    }

    fn resolve_secret_keeps_new_secret<B: BackendFixture>() {
        let resolved = resolve_secret_for_request::<B>(
            B::configured(true, "NEW"),
            Some(B::configured(true, "SECRET")),
            true,
        );
        assert_eq!(B::secret(&resolved), "NEW");
    }

    fn persist_sync_error_updates_status_without_overwriting_credentials<B: BackendFixture>() {
        use_test_home(&format!("{}-error-status", B::ID));
        let mut current = B::configured(true, "SECRET");
        B::store_settings(current.clone()).expect("seed settings");

        persist_sync_error::<B>(
            &mut current,
            &AppError::Config("boom".to_string()),
            "manual",
        );

        let after = B::load_settings().expect("read settings");
        assert_eq!(B::identity(&after), B::identity(&current));
        assert_eq!(B::secret(&after), "SECRET");
        let status = B::status(&after);
        assert!(
            status
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("boom"),
            "status error should be updated"
        );
        assert_eq!(status.last_error_source.as_deref(), Some("manual"));
    }

    fn persist_sync_error_marks_conflicts<B: BackendFixture>() {
        use_test_home(&format!("{}-conflict-status", B::ID));
        let mut current = B::configured(true, "SECRET");
        B::store_settings(current.clone()).expect("seed settings");

        let conflict = crate::services::sync_protocol::sync_conflict_error("laptop", "now");
        persist_sync_error::<B>(&mut current, &conflict, "manual");

        let after = B::load_settings().expect("read settings");
        assert_eq!(
            B::status(&after).last_error_source.as_deref(),
            Some("conflict")
        );
    }

    fn require_enabled_settings_rejects_missing_config<B: BackendFixture>() {
        use_test_home(&format!("{}-missing", B::ID));
        let err = require_enabled_settings::<B>().expect_err("missing settings should fail");
        assert!(
            err.contains("not configured") || err.contains("未配置"),
            "unexpected error: {err}"
        );
    }

    fn require_enabled_settings_rejects_disabled_config<B: BackendFixture>() {
        use_test_home(&format!("{}-disabled", B::ID));
        B::store_settings(B::configured(false, "SECRET")).expect("seed disabled settings");

        let err = require_enabled_settings::<B>().expect_err("disabled settings should fail");
        assert!(
            err.contains("disabled") || err.contains("未启用"),
            "unexpected error: {err}"
        );
    }

    fn require_enabled_settings_returns_settings_when_enabled<B: BackendFixture>() {
        use_test_home(&format!("{}-enabled", B::ID));
        let configured = B::configured(true, "SECRET");
        B::store_settings(configured.clone()).expect("seed enabled settings");

        let settings =
            require_enabled_settings::<B>().expect("enabled settings should be accepted");
        assert!(B::enabled(&settings));
        assert_eq!(B::identity(&settings), B::identity(&configured));
    }

    async fn save_settings_preserves_secret_and_status<B: BackendFixture>() {
        use_test_home(&format!("{}-save", B::ID));
        let mut stored = B::configured(true, "SECRET");
        B::status_mut(&mut stored).last_sync_at = Some(42);
        B::store_settings(stored).expect("seed settings");

        super::save_settings::<B>(B::configured(true, ""), None, None)
            .await
            .expect("save settings");

        let after = B::load_settings().expect("read settings");
        assert_eq!(B::secret(&after), "SECRET");
        assert_eq!(B::status(&after).last_sync_at, Some(42));
    }

    macro_rules! backend_suite {
        ($module:ident, $backend:ty) => {
            mod $module {
                use super::*;

                #[tokio::test]
                #[serial]
                async fn sync_lock_serializes_concurrent_access() {
                    super::sync_lock_serializes_concurrent_access().await;
                }

                #[tokio::test]
                #[serial]
                async fn map_sync_result_runs_error_handler_after_lock_release() {
                    super::map_sync_result_runs_error_handler_after_lock_release().await;
                }

                #[test]
                fn resolve_secret_preserves_existing_when_requested() {
                    super::resolve_secret_preserves_existing_when_requested::<$backend>();
                }

                #[test]
                fn resolve_secret_allows_explicit_empty_secret() {
                    super::resolve_secret_allows_explicit_empty_secret::<$backend>();
                }

                #[test]
                fn resolve_secret_keeps_new_secret() {
                    super::resolve_secret_keeps_new_secret::<$backend>();
                }

                #[test]
                #[serial]
                fn persist_sync_error_updates_status_without_overwriting_credentials() {
                    super::persist_sync_error_updates_status_without_overwriting_credentials::<
                        $backend,
                    >();
                }

                #[test]
                #[serial]
                fn persist_sync_error_marks_conflicts() {
                    super::persist_sync_error_marks_conflicts::<$backend>();
                }

                #[test]
                #[serial]
                fn require_enabled_settings_rejects_missing_config() {
                    super::require_enabled_settings_rejects_missing_config::<$backend>();
                }

                #[test]
                #[serial]
                fn require_enabled_settings_rejects_disabled_config() {
                    super::require_enabled_settings_rejects_disabled_config::<$backend>();
                }

                #[test]
                #[serial]
                fn require_enabled_settings_returns_settings_when_enabled() {
                    super::require_enabled_settings_returns_settings_when_enabled::<$backend>();
                }

                #[tokio::test]
                #[serial]
                async fn save_settings_preserves_secret_and_status() {
                    super::save_settings_preserves_secret_and_status::<$backend>().await;
                }
            }
        };
    }

    backend_suite!(webdav, WebDavBackend);
    backend_suite!(s3, S3Backend);

    /// CCS-914: a WebDAV config with `http` to a public host is refused
    /// unless the user overrides it.
    #[tokio::test]
    #[serial]
    async fn saving_insecure_http_to_a_public_host_needs_the_override() {
        use_test_home("webdav-http");
        let mut settings = WebDavBackend::configured(true, "SECRET");
        settings.base_url = "http://dav.example.com/dav/".to_string();
        let err = super::save_settings::<WebDavBackend>(settings.clone(), Some(true), Some(true))
            .await
            .unwrap_err();
        assert!(err.contains("http"), "{err}");
        assert!(WebDavBackend::load_settings().is_none(), "nothing saved");

        settings.allow_insecure_http = true;
        super::save_settings::<WebDavBackend>(settings, Some(true), Some(true))
            .await
            .expect("saved with the override");
        let saved = WebDavBackend::load_settings().unwrap();
        assert!(saved.allow_insecure_http);
    }

    /// CCS-914: a new remote is end-to-end encrypted by default: without a
    /// passphrase it is saved only with the explicit opt-out; with one it
    /// is saved as is; an existing remote keeps saving without either.
    async fn new_remote_defaults_to_end_to_end_encryption<B: BackendFixture>() {
        use_test_home(&format!("{}-e2e-default", B::ID));
        crate::services::sync_crypto::set_test_passphrase(None);
        let err = super::save_settings::<B>(B::configured(true, "SECRET"), Some(true), None)
            .await
            .unwrap_err();
        assert!(err.contains("sync.e2e_passphrase_required"), "{err}");
        assert!(B::load_settings().is_none(), "nothing saved");

        // The explicit opt-out saves a plaintext remote.
        super::save_settings::<B>(B::configured(true, "SECRET"), Some(true), Some(true))
            .await
            .expect("opt-out");
        // Editing that existing remote (same location) needs no opt-out.
        super::save_settings::<B>(B::configured(false, "SECRET"), Some(true), None)
            .await
            .expect("existing remote keeps working");

        // With a passphrase a new remote saves without the opt-out.
        use_test_home(&format!("{}-e2e-passphrase", B::ID));
        crate::services::sync_crypto::set_test_passphrase(Some("correct horse battery"));
        let saved =
            super::save_settings::<B>(B::configured(true, "SECRET"), Some(true), None).await;
        crate::services::sync_crypto::set_test_passphrase(None);
        saved.expect("encrypted remote");
    }

    #[tokio::test]
    #[serial]
    async fn new_webdav_remote_defaults_to_end_to_end_encryption() {
        new_remote_defaults_to_end_to_end_encryption::<WebDavBackend>().await;
    }

    #[tokio::test]
    #[serial]
    async fn new_s3_remote_defaults_to_end_to_end_encryption() {
        new_remote_defaults_to_end_to_end_encryption::<S3Backend>().await;
    }
}
