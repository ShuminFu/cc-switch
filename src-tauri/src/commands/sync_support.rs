use serde_json::{json, Value};

use crate::error::AppError;
use crate::services::provider::ProviderService;
use crate::settings;
use crate::store::AppState;

/// Re-project the imported/restored data into live configs.
///
/// `state` must be (a clone of) the managed `AppState`: the sync takes the
/// per-app switch locks of its `ProxyService`, which only serialize it with
/// takeover toggles, hot switches and failover when they are the app's locks.
pub(crate) fn run_post_import_sync(state: &AppState) -> Result<(), AppError> {
    ProviderService::sync_current_to_live(state)?;
    settings::reload_settings()?;
    Ok(())
}

fn post_sync_warning<E: std::fmt::Display>(err: E) -> String {
    AppError::localized(
        "sync.post_operation_sync_failed",
        format!("后置同步状态失败: {err}"),
        format!("Post-operation synchronization failed: {err}"),
    )
    .to_string()
}

pub(crate) fn post_sync_warning_from_result(
    result: Result<Result<(), AppError>, String>,
) -> Option<String> {
    match result {
        Ok(Ok(())) => None,
        Ok(Err(err)) => Some(post_sync_warning(err)),
        Err(err) => Some(post_sync_warning(err)),
    }
}

pub(crate) fn attach_warning(mut value: Value, warning: Option<String>) -> Value {
    if let Some(message) = warning {
        if let Some(obj) = value.as_object_mut() {
            obj.insert("warning".to_string(), Value::String(message));
        }
    }
    value
}

pub(crate) fn success_payload_with_warning(backup_id: String, warning: Option<String>) -> Value {
    attach_warning(
        json!({
            "success": true,
            "message": "SQL imported successfully",
            "backupId": backup_id
        }),
        warning,
    )
}

#[cfg(test)]
mod tests {
    use super::{attach_warning, post_sync_warning_from_result, run_post_import_sync};
    use crate::app_config::AppType;
    use crate::database::Database;
    use crate::provider::Provider;
    use crate::store::AppState;
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;
    use std::time::Duration;

    struct TestHome {
        _dir: tempfile::TempDir,
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("create temp home");
            let saved = ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"]
                .into_iter()
                .map(|key| {
                    let previous = std::env::var_os(key);
                    std::env::set_var(key, dir.path());
                    (key, previous)
                })
                .collect();
            Self { _dir: dir, saved }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            for (key, previous) in self.saved.drain(..) {
                match previous {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    fn claude_provider(id: &str, token: &str) -> Provider {
        Provider::with_id(
            id.into(),
            format!("Claude {id}"),
            json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": token,
                    "ANTHROPIC_BASE_URL": format!("https://{id}.example")
                }
            }),
            None,
        )
    }

    async fn claude_backup(state: &AppState) -> String {
        state
            .db
            .get_live_backup("claude")
            .await
            .expect("get live backup")
            .expect("backup exists")
            .original_config
    }

    /// A failover hot switch holds the managed state's switch lock while it moves
    /// Claude from A to B; the post-import sync must wait for it instead of
    /// writing A's settings into the restore backup after B's.
    #[tokio::test(flavor = "multi_thread")]
    #[serial]
    async fn run_post_import_sync_waits_for_managed_switch_lock() {
        let _home = TestHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let state = AppState::new(Arc::new(Database::memory().expect("init db")));
        let provider_a = claude_provider("a", "token-a");
        let provider_b = claude_provider("b", "token-b");
        for provider in [&provider_a, &provider_b] {
            state
                .db
                .save_provider("claude", provider)
                .expect("save provider");
        }
        state
            .db
            .set_current_provider("claude", "a")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Claude, Some("a"))
            .expect("set local current provider");
        state
            .db
            .save_live_backup(
                "claude",
                &serde_json::to_string(&provider_a.settings_config).expect("serialize"),
            )
            .await
            .expect("seed live backup");

        let guard = state.proxy_service.lock_switch_for_app("claude").await;
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let mut handle = tokio::task::spawn_blocking({
            let state = state.clone();
            move || {
                let _ = started_tx.send(());
                run_post_import_sync(&state)
            }
        });
        started_rx.await.expect("post-import sync started");
        assert!(
            tokio::time::timeout(Duration::from_millis(50), &mut handle)
                .await
                .is_err(),
            "post-import sync must wait for the managed per-app switch lock"
        );

        state
            .db
            .set_current_provider("claude", "b")
            .expect("switch db current provider");
        crate::settings::set_current_provider(&AppType::Claude, Some("b"))
            .expect("switch local current provider");
        state
            .proxy_service
            .update_live_backup_from_provider_inner("claude", &provider_b)
            .await
            .expect("write B backup");
        let failover_backup = claude_backup(&state).await;
        drop(guard);

        handle
            .await
            .expect("join post-import sync")
            .expect("post-import sync");
        assert_eq!(
            claude_backup(&state).await,
            failover_backup,
            "the restore backup must keep the provider failover switched to"
        );
    }

    #[test]
    fn post_sync_warning_from_result_returns_none_on_success() {
        let warning = post_sync_warning_from_result(Ok(Ok(())));
        assert!(warning.is_none());
    }

    #[test]
    fn post_sync_warning_from_result_returns_some_on_sync_error() {
        let warning =
            post_sync_warning_from_result(Ok(Err(crate::error::AppError::Config("boom".into()))));
        assert!(warning.is_some());
    }

    #[tokio::test]
    async fn post_sync_warning_from_result_returns_some_on_join_error() {
        let handle = tokio::spawn(async move {
            panic!("forced join error");
        });
        let join_err = handle.await.expect_err("task should panic");
        let warning = post_sync_warning_from_result(Err(join_err.to_string()));
        assert!(warning.is_some());
    }

    #[test]
    fn attach_warning_adds_warning_without_dropping_existing_fields() {
        let payload = json!({ "status": "downloaded" });
        let updated = attach_warning(payload, Some("post sync warning".to_string()));
        assert_eq!(
            updated.get("status").and_then(|v| v.as_str()),
            Some("downloaded")
        );
        assert_eq!(
            updated.get("warning").and_then(|v| v.as_str()),
            Some("post sync warning")
        );
    }
}
