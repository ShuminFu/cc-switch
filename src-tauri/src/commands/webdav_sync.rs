#![allow(non_snake_case)]

use serde_json::{json, Value};
use tauri::State;

use crate::commands::sync_support::{
    attach_warning, post_sync_warning_from_result, run_post_import_sync,
};
use crate::error::AppError;
use crate::services::sync_protocol::UploadMode;
use crate::services::webdav::parse_base_url;
use crate::services::webdav_sync as webdav_sync_service;
use crate::settings::{self, WebDavSyncSettings};
use crate::store::AppState;

fn persist_sync_error(settings: &mut WebDavSyncSettings, error: &AppError, source: &str) {
    settings.status.last_error = Some(error.to_string());
    settings.status.last_error_source = Some(source.to_string());
    // `settings` was read before waiting for the sync lock; writing its whole status
    // back could undo the remote hash another sync recorded meanwhile.
    let _ = settings::update_webdav_sync_error(error.to_string(), source);
}

fn webdav_not_configured_error() -> String {
    AppError::localized(
        "webdav.sync.not_configured",
        "未配置 WebDAV 同步",
        "WebDAV sync is not configured.",
    )
    .to_string()
}

fn webdav_sync_disabled_error() -> String {
    AppError::localized(
        "webdav.sync.disabled",
        "WebDAV 同步未启用",
        "WebDAV sync is disabled.",
    )
    .to_string()
}

fn require_enabled_webdav_settings() -> Result<WebDavSyncSettings, String> {
    let settings = settings::get_webdav_sync_settings().ok_or_else(webdav_not_configured_error)?;
    if !settings.enabled {
        return Err(webdav_sync_disabled_error());
    }
    Ok(settings)
}

/// Whether two configurations address the same account: same scheme, host,
/// port and username. Path, remote root and profile may differ.
fn same_webdav_identity(new: &WebDavSyncSettings, old: &WebDavSyncSettings) -> bool {
    let (Ok(new_url), Ok(old_url)) = (parse_base_url(&new.base_url), parse_base_url(&old.base_url))
    else {
        return false;
    };
    let host = |url: &reqwest::Url| url.host_str().map(str::to_ascii_lowercase);
    new_url.scheme() == old_url.scheme()
        && host(&new_url) == host(&old_url)
        && new_url.port_or_known_default() == old_url.port_or_known_default()
        && new.username.trim() == old.username.trim()
}

/// Fills an empty incoming password with the stored one when the frontend asks
/// to preserve it. The stored password is only reused for the same server and
/// username, so it is never sent (as Basic auth) to a host it was not meant for.
fn resolve_password_for_request(
    mut incoming: WebDavSyncSettings,
    existing: Option<WebDavSyncSettings>,
    preserve_empty_password: bool,
) -> Result<WebDavSyncSettings, AppError> {
    let Some(existing_settings) = existing else {
        return Ok(incoming);
    };
    if !preserve_empty_password
        || !incoming.password.is_empty()
        || existing_settings.password.is_empty()
    {
        return Ok(incoming);
    }
    if !same_webdav_identity(&incoming, &existing_settings) {
        return Err(AppError::localized(
            "webdav.password.required_for_new_server",
            "服务器地址或用户名已更改，请重新输入密码",
            "Server address or username changed; please re-enter the password.",
        ));
    }
    incoming.password = existing_settings.password;
    Ok(incoming)
}

#[cfg(test)]
fn webdav_sync_mutex() -> &'static tokio::sync::Mutex<()> {
    webdav_sync_service::sync_mutex()
}

async fn run_with_webdav_lock<T, Fut>(operation: Fut) -> Result<T, AppError>
where
    Fut: std::future::Future<Output = Result<T, AppError>>,
{
    webdav_sync_service::run_with_sync_lock(operation).await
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

#[tauri::command]
pub async fn webdav_test_connection(
    settings: WebDavSyncSettings,
    #[allow(non_snake_case)] preserveEmptyPassword: Option<bool>,
) -> Result<Value, String> {
    let preserve_empty = preserveEmptyPassword.unwrap_or(true);
    let resolved = resolve_password_for_request(
        settings,
        settings::get_webdav_sync_settings(),
        preserve_empty,
    )
    .map_err(|e| e.to_string())?;
    webdav_sync_service::check_connection(&resolved)
        .await
        .map_err(|e| e.to_string())?;
    Ok(json!({
        "success": true,
        "message": "WebDAV connection ok"
    }))
}

#[tauri::command]
pub async fn webdav_sync_upload(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    let mut settings = require_enabled_webdav_settings()?;

    let result = run_with_webdav_lock(webdav_sync_service::upload(
        &db,
        &mut settings,
        UploadMode::Force,
    ))
    .await;
    map_sync_result(result, |error| {
        persist_sync_error(&mut settings, error, "manual")
    })
}

#[tauri::command]
pub async fn webdav_sync_download(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    let app_state = state.inner().clone();
    let mut settings = require_enabled_webdav_settings()?;
    let auto_sync_suppression = crate::services::webdav_auto_sync::AutoSyncSuppressionGuard::new();

    let sync_result = run_with_webdav_lock(async {
        let result = webdav_sync_service::download(&db, &mut settings).await;
        if result.is_ok() {
            auto_sync_suppression.mark_local_config_replaced();
        }
        result
    })
    .await;
    let mut result = map_sync_result(sync_result, |error| {
        persist_sync_error(&mut settings, error, "manual")
    })?;

    // Post-download sync is best-effort: snapshot restore has already succeeded.
    let warning = post_sync_warning_from_result(
        tauri::async_runtime::spawn_blocking(move || run_post_import_sync(&app_state))
            .await
            .map_err(|e| e.to_string()),
    );
    if let Some(msg) = warning.as_ref() {
        log::warn!("[WebDAV] post-download sync warning: {msg}");
    }
    result = attach_warning(result, warning);

    Ok(result)
}

#[tauri::command]
pub async fn webdav_sync_save_settings(
    settings: WebDavSyncSettings,
    #[allow(non_snake_case)] passwordTouched: Option<bool>,
) -> Result<Value, String> {
    let password_touched = passwordTouched.unwrap_or(false);
    let existing = settings::get_webdav_sync_settings();
    let mut sync_settings =
        resolve_password_for_request(settings, existing.clone(), !password_touched)
            .map_err(|e| e.to_string())?;

    // Preserve server-owned fields that the frontend does not manage
    if let Some(existing_settings) = existing {
        sync_settings.status = existing_settings.status;
    }

    sync_settings.normalize();
    sync_settings.validate().map_err(|e| e.to_string())?;
    settings::set_webdav_sync_settings(Some(sync_settings)).map_err(|e| e.to_string())?;
    Ok(json!({ "success": true }))
}

#[tauri::command]
pub async fn webdav_sync_fetch_remote_info() -> Result<Value, String> {
    let settings = require_enabled_webdav_settings()?;
    let info = webdav_sync_service::fetch_remote_info(&settings)
        .await
        .map_err(|e| e.to_string())?;
    Ok(info.unwrap_or(json!({ "empty": true })))
}

#[cfg(test)]
mod tests {
    use super::{
        map_sync_result, persist_sync_error, require_enabled_webdav_settings,
        resolve_password_for_request, run_with_webdav_lock, webdav_sync_mutex,
    };
    use crate::error::AppError;
    use crate::settings::{AppSettings, WebDavSyncSettings, WebDavSyncStatus};
    use serial_test::serial;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn webdav_sync_mutex_is_singleton() {
        let a = webdav_sync_mutex() as *const _;
        let b = webdav_sync_mutex() as *const _;
        assert_eq!(a, b);
    }

    #[tokio::test]
    #[serial]
    async fn webdav_sync_mutex_serializes_concurrent_access() {
        let guard = webdav_sync_mutex().lock().await;
        let acquired = Arc::new(AtomicBool::new(false));
        let acquired_bg = Arc::clone(&acquired);

        let waiter = tokio::spawn(async move {
            let _inner_guard = webdav_sync_mutex().lock().await;
            acquired_bg.store(true, Ordering::SeqCst);
        });

        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(!acquired.load(Ordering::SeqCst));

        drop(guard);
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("background task should complete after lock release")
            .expect("background task should not panic");

        assert!(acquired.load(Ordering::SeqCst));
    }

    #[tokio::test]
    #[serial]
    async fn map_sync_result_runs_error_handler_after_lock_release() {
        let result = run_with_webdav_lock(async {
            Err::<(), AppError>(AppError::Config("boom".to_string()))
        })
        .await;

        let mut lock_released = false;
        let mapped = map_sync_result(result, |_| {
            lock_released = webdav_sync_mutex().try_lock().is_ok();
        });

        assert!(mapped.is_err());
        assert!(lock_released);
    }

    fn stored_settings() -> WebDavSyncSettings {
        WebDavSyncSettings {
            base_url: "https://dav.example.com/dav/".to_string(),
            username: "alice".to_string(),
            password: "secret".to_string(),
            ..WebDavSyncSettings::default()
        }
    }

    fn incoming_with(base_url: &str, username: &str) -> WebDavSyncSettings {
        WebDavSyncSettings {
            base_url: base_url.to_string(),
            username: username.to_string(),
            password: String::new(),
            ..WebDavSyncSettings::default()
        }
    }

    fn assert_requires_new_password(result: Result<WebDavSyncSettings, AppError>) {
        match result {
            Err(AppError::Localized { key, .. }) => {
                assert_eq!(key, "webdav.password.required_for_new_server")
            }
            other => panic!("expected password re-entry error, got {other:?}"),
        }
    }

    #[test]
    fn resolve_password_for_request_preserves_existing_when_requested() {
        let incoming = incoming_with("https://dav.example.com/dav/", "alice");
        let resolved = resolve_password_for_request(incoming, Some(stored_settings()), true)
            .expect("same server keeps the stored password");
        assert_eq!(resolved.password, "secret");
    }

    #[test]
    fn resolve_password_for_request_reuses_password_for_path_only_changes() {
        let mut incoming = incoming_with("HTTPS://DAV.example.com:443/other/path", " alice ");
        incoming.remote_root = "another-root".to_string();
        incoming.profile = "work".to_string();
        let resolved = resolve_password_for_request(incoming, Some(stored_settings()), true)
            .expect("path, root and profile changes keep the stored password");
        assert_eq!(resolved.password, "secret");
    }

    #[test]
    fn resolve_password_for_request_rejects_changed_server_or_username() {
        for (base_url, username) in [
            ("https://evil.example.com/dav/", "alice"),
            ("https://dav.example.com:8443/dav/", "alice"),
            ("http://dav.example.com/dav/", "alice"),
            ("https://dav.example.com/dav/", "bob"),
        ] {
            let result = resolve_password_for_request(
                incoming_with(base_url, username),
                Some(stored_settings()),
                true,
            );
            assert_requires_new_password(result);
        }
    }

    #[test]
    fn resolve_password_for_request_does_not_reuse_for_unparsable_url() {
        assert_requires_new_password(resolve_password_for_request(
            incoming_with("not a url", "alice"),
            Some(stored_settings()),
            true,
        ));

        let mut broken_stored = stored_settings();
        broken_stored.base_url = "::invalid::".to_string();
        assert_requires_new_password(resolve_password_for_request(
            incoming_with("https://dav.example.com/dav/", "alice"),
            Some(broken_stored),
            true,
        ));
    }

    #[test]
    fn resolve_password_for_request_allows_explicit_empty_password() {
        let incoming = incoming_with("https://dav.example.com", "alice");
        let resolved = resolve_password_for_request(incoming, Some(stored_settings()), false)
            .expect("explicit password is used as-is");
        assert!(resolved.password.is_empty());

        let moved = incoming_with("https://other.example.com", "alice");
        let resolved = resolve_password_for_request(moved, Some(stored_settings()), false)
            .expect("explicit password is used as-is even for a new server");
        assert!(resolved.password.is_empty());
    }

    #[test]
    fn resolve_password_for_request_keeps_explicit_password_for_new_server() {
        let mut incoming = incoming_with("https://other.example.com/dav/", "bob");
        incoming.password = "fresh".to_string();
        let resolved = resolve_password_for_request(incoming, Some(stored_settings()), true)
            .expect("a typed password needs no reuse");
        assert_eq!(resolved.password, "fresh");
    }

    #[test]
    fn resolve_password_for_request_without_stored_password_never_errors() {
        let incoming = incoming_with("https://other.example.com/dav/", "bob");
        let resolved = resolve_password_for_request(incoming.clone(), None, true)
            .expect("nothing stored, nothing to reuse");
        assert!(resolved.password.is_empty());

        let mut stored = stored_settings();
        stored.password.clear();
        let resolved = resolve_password_for_request(incoming, Some(stored), true)
            .expect("empty stored password, nothing to reuse");
        assert!(resolved.password.is_empty());
    }

    #[test]
    #[serial]
    fn persist_sync_error_updates_status_without_overwriting_credentials() {
        let test_home = std::env::temp_dir().join("cc-switch-sync-error-status-test");
        let _ = std::fs::remove_dir_all(&test_home);
        std::fs::create_dir_all(&test_home).expect("create test home");
        std::env::set_var("CC_SWITCH_TEST_HOME", &test_home);

        crate::settings::update_settings(AppSettings::default()).expect("reset settings");
        let mut current = WebDavSyncSettings {
            enabled: true,
            base_url: "https://dav.example.com/dav/".to_string(),
            username: "alice".to_string(),
            password: "secret".to_string(),
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };
        crate::settings::set_webdav_sync_settings(Some(current.clone()))
            .expect("seed webdav settings");

        persist_sync_error(
            &mut current,
            &crate::error::AppError::Config("boom".to_string()),
            "manual",
        );

        let after = crate::settings::get_webdav_sync_settings().expect("read webdav settings");
        assert_eq!(after.base_url, "https://dav.example.com/dav/");
        assert_eq!(after.username, "alice");
        assert_eq!(after.password, "secret");
        assert_eq!(after.remote_root, "cc-switch-sync");
        assert_eq!(after.profile, "default");
        assert!(
            after
                .status
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("boom"),
            "status error should be updated"
        );
        assert_eq!(after.status.last_error_source.as_deref(), Some("manual"));
    }

    /// A manual sync reads its settings before waiting for the sync lock. When it then
    /// fails, only the error may be recorded: the status a sync that held the lock
    /// meanwhile stored (here the remote hash H1) must survive.
    #[test]
    #[serial]
    fn persist_sync_error_keeps_status_recorded_by_another_sync() {
        let test_home = std::env::temp_dir().join("cc-switch-sync-error-keeps-remote-hash-test");
        let _ = std::fs::remove_dir_all(&test_home);
        std::fs::create_dir_all(&test_home).expect("create test home");
        std::env::set_var("CC_SWITCH_TEST_HOME", &test_home);

        crate::settings::update_settings(AppSettings::default()).expect("reset settings");
        let mut stale = WebDavSyncSettings {
            enabled: true,
            base_url: "https://dav.example.com/dav/".to_string(),
            username: "alice".to_string(),
            password: "secret".to_string(),
            ..WebDavSyncSettings::default()
        };
        stale.status = WebDavSyncStatus {
            last_sync_at: Some(100),
            last_remote_manifest_hash: Some("H0".to_string()),
            last_local_manifest_hash: Some("H0".to_string()),
            last_remote_etag: Some("etag-0".to_string()),
            ..WebDavSyncStatus::default()
        };
        let mut stored = stale.clone();
        stored.status = WebDavSyncStatus {
            last_sync_at: Some(200),
            last_remote_manifest_hash: Some("H1".to_string()),
            last_local_manifest_hash: Some("H1".to_string()),
            last_remote_etag: Some("etag-1".to_string()),
            ..WebDavSyncStatus::default()
        };
        crate::settings::set_webdav_sync_settings(Some(stored)).expect("seed settings");

        persist_sync_error(
            &mut stale,
            &AppError::Config("network down".to_string()),
            "manual",
        );

        let after = crate::settings::get_webdav_sync_settings()
            .expect("read settings")
            .status;
        assert_eq!(after.last_remote_manifest_hash.as_deref(), Some("H1"));
        assert_eq!(after.last_local_manifest_hash.as_deref(), Some("H1"));
        assert_eq!(after.last_remote_etag.as_deref(), Some("etag-1"));
        assert_eq!(after.last_sync_at, Some(200));
        assert!(
            after
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("network down"),
            "the error must still be recorded"
        );
        assert_eq!(after.last_error_source.as_deref(), Some("manual"));
    }

    #[test]
    #[serial]
    fn require_enabled_webdav_settings_rejects_disabled_config() {
        let test_home = std::env::temp_dir().join("cc-switch-sync-enabled-disabled-test");
        let _ = std::fs::remove_dir_all(&test_home);
        std::fs::create_dir_all(&test_home).expect("create test home");
        std::env::set_var("CC_SWITCH_TEST_HOME", &test_home);

        crate::settings::update_settings(AppSettings::default()).expect("reset settings");
        crate::settings::set_webdav_sync_settings(Some(WebDavSyncSettings {
            enabled: false,
            base_url: "https://dav.example.com/dav/".to_string(),
            username: "alice".to_string(),
            password: "secret".to_string(),
            ..WebDavSyncSettings::default()
        }))
        .expect("seed disabled webdav settings");

        let err = require_enabled_webdav_settings().expect_err("disabled settings should fail");
        assert!(
            err.contains("disabled") || err.contains("未启用"),
            "unexpected error: {err}"
        );
    }

    #[test]
    #[serial]
    fn require_enabled_webdav_settings_returns_settings_when_enabled() {
        let test_home = std::env::temp_dir().join("cc-switch-sync-enabled-ok-test");
        let _ = std::fs::remove_dir_all(&test_home);
        std::fs::create_dir_all(&test_home).expect("create test home");
        std::env::set_var("CC_SWITCH_TEST_HOME", &test_home);

        crate::settings::update_settings(AppSettings::default()).expect("reset settings");
        crate::settings::set_webdav_sync_settings(Some(WebDavSyncSettings {
            enabled: true,
            base_url: "https://dav.example.com/dav/".to_string(),
            username: "alice".to_string(),
            password: "secret".to_string(),
            ..WebDavSyncSettings::default()
        }))
        .expect("seed enabled webdav settings");

        let settings =
            require_enabled_webdav_settings().expect("enabled settings should be accepted");
        assert!(settings.enabled);
        assert_eq!(settings.base_url, "https://dav.example.com/dav/");
    }
}
