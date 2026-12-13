use serde_json::{json, Value};

use crate::error::AppError;
use crate::services::provider::ProviderService;
use crate::settings;
use crate::store::AppState;

/// 导入 / 云同步下载 / 备份恢复之后，把数据库状态重新投影到各应用的 live 配置。
///
/// 使用应用托管的 [`AppState`]（而不是新建一个），以共享正在运行的代理服务与切换锁。
pub(crate) fn run_post_import_sync(state: &AppState) -> Result<(), AppError> {
    // live 同步失败（已按应用聚合）也要重载设置，再把同步错误交给调用方作为警告
    let sync_result = ProviderService::sync_current_to_live(state);
    settings::reload_settings()?;
    sync_result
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
    use super::{attach_warning, post_sync_warning_from_result};
    use serde_json::json;

    #[test]
    #[serial_test::serial]
    fn run_post_import_sync_reloads_settings_even_when_live_sync_fails() {
        use crate::app_config::AppType;
        use crate::provider::Provider;
        use std::sync::Arc;

        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().unwrap();
        let db = Arc::new(crate::Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        // Gemini current provider without GEMINI_API_KEY: its live sync fails
        db.save_provider(
            "gemini",
            &Provider::with_id(
                "nokey".into(),
                "No key".into(),
                json!({
                    "env": { "GOOGLE_GEMINI_BASE_URL": "https://relay.example" },
                    "config": {}
                }),
                None,
            ),
        )
        .unwrap();
        db.set_current_provider("gemini", "nokey").unwrap();

        // 磁盘上的设置（例如刚恢复的备份）与内存不同：必须被重新加载
        let settings_dir = home.path().join(".cc-switch");
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("settings.json"),
            r#"{ "currentProviderClaude": "from-disk" }"#,
        )
        .unwrap();

        let err = super::run_post_import_sync(&state).expect_err("gemini sync fails");
        assert!(err.to_string().contains("gemini"), "{err}");
        assert_eq!(
            crate::settings::get_current_provider(&AppType::Claude).as_deref(),
            Some("from-disk")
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
