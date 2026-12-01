use std::sync::Arc;

use crate::database::Database;
use crate::error::AppError;
use crate::services::provider::ProviderService;
use crate::services::sync_results::OperationResult;
use crate::settings;
use crate::store::AppState;

pub(crate) fn run_post_import_sync(db: Arc<Database>) -> Result<(), AppError> {
    let app_state = AppState::new(db);
    ProviderService::sync_current_to_live(&app_state)?;
    settings::reload_settings()?;
    Ok(())
}

/// Warning attached to a successful import / download whose follow-up sync
/// failed (logged; the UI shows its own partial-success text).
fn post_sync_warning<E: std::fmt::Display>(err: E) -> String {
    format!("Post-operation synchronization failed: {err}")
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

pub(crate) fn success_payload_with_warning(
    backup_id: String,
    warning: Option<String>,
) -> OperationResult {
    OperationResult {
        backup_id: Some(backup_id),
        warning,
        ..OperationResult::ok_with("SQL imported successfully")
    }
}

#[cfg(test)]
mod tests {
    use super::{post_sync_warning_from_result, success_payload_with_warning};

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
    fn success_payload_keeps_the_former_json_shape() {
        let payload = serde_json::to_value(success_payload_with_warning(
            "b1".to_string(),
            Some("post sync warning".to_string()),
        ))
        .unwrap();
        assert_eq!(
            payload,
            serde_json::json!({
                "success": true,
                "message": "SQL imported successfully",
                "backupId": "b1",
                "warning": "post sync warning"
            })
        );
    }
}
