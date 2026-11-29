//! Custom endpoints management
//!
//! Handles CRUD operations for provider custom endpoints.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::settings::CustomEndpoint;
use crate::store::AppState;

/// Get custom endpoints list for a provider
pub fn get_custom_endpoints(
    state: &AppState,
    app_type: AppType,
    provider_id: &str,
) -> Result<Vec<CustomEndpoint>, AppError> {
    let providers = state.db.get_all_providers(app_type.as_str())?;
    let Some(provider) = providers.get(provider_id) else {
        return Ok(vec![]);
    };
    let Some(meta) = provider.meta.as_ref() else {
        return Ok(vec![]);
    };
    if meta.custom_endpoints.is_empty() {
        return Ok(vec![]);
    }

    let mut result: Vec<_> = meta.custom_endpoints.values().cloned().collect();
    result.sort_by_key(|ep| std::cmp::Reverse(ep.added_at));
    Ok(result)
}

/// Add a custom endpoint to a provider
pub fn add_custom_endpoint(
    state: &AppState,
    app_type: AppType,
    provider_id: &str,
    url: String,
) -> Result<(), AppError> {
    let normalized = url.trim().trim_end_matches('/').to_string();
    if normalized.is_empty() {
        return Err(AppError::localized(
            "provider.endpoint.url_required",
            "URL 不能为空",
            "URL cannot be empty",
        ));
    }

    state
        .db
        .add_custom_endpoint(app_type.as_str(), provider_id, &normalized)?;
    Ok(())
}

/// Remove a custom endpoint from a provider
pub fn remove_custom_endpoint(
    state: &AppState,
    app_type: AppType,
    provider_id: &str,
    url: String,
) -> Result<(), AppError> {
    let normalized = url.trim().trim_end_matches('/').to_string();
    state
        .db
        .remove_custom_endpoint(app_type.as_str(), provider_id, &normalized)?;
    Ok(())
}

/// Update endpoint last used timestamp
pub fn update_endpoint_last_used(
    state: &AppState,
    app_type: AppType,
    provider_id: &str,
    url: String,
) -> Result<(), AppError> {
    let normalized = url.trim().trim_end_matches('/').to_string();

    // Get provider, update last_used, save back
    let mut providers = state.db.get_all_providers(app_type.as_str())?;
    if let Some(provider) = providers.get_mut(provider_id) {
        if let Some(meta) = provider.meta.as_mut() {
            if let Some(endpoint) = meta.custom_endpoints.get_mut(&normalized) {
                endpoint.last_used = Some(now_millis());
                state.db.save_provider(app_type.as_str(), provider)?;
            }
        }
    }
    Ok(())
}

/// Get current timestamp in milliseconds
fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn state_with_provider() -> AppState {
        let db = Arc::new(crate::database::Database::memory().unwrap());
        let provider: crate::provider::Provider = serde_json::from_value(serde_json::json!({
            "id": "p1", "name": "P1", "settingsConfig": {"env": {}}
        }))
        .unwrap();
        db.save_provider("claude", &provider).unwrap();
        AppState::new(db)
    }

    #[test]
    fn add_list_and_remove_endpoints() {
        let state = state_with_provider();
        add_custom_endpoint(
            &state,
            AppType::Claude,
            "p1",
            " https://a.example/v1/ ".into(),
        )
        .unwrap();
        add_custom_endpoint(&state, AppType::Claude, "p1", "https://b.example".into()).unwrap();
        let urls: Vec<String> = get_custom_endpoints(&state, AppType::Claude, "p1")
            .unwrap()
            .into_iter()
            .map(|e| e.url)
            .collect();
        assert!(
            urls.contains(&"https://a.example/v1".to_string()),
            "{urls:?}"
        );
        assert_eq!(urls.len(), 2);

        remove_custom_endpoint(
            &state,
            AppType::Claude,
            "p1",
            "https://a.example/v1/".into(),
        )
        .unwrap();
        assert_eq!(
            get_custom_endpoints(&state, AppType::Claude, "p1")
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn empty_url_is_rejected() {
        let state = state_with_provider();
        let err = add_custom_endpoint(&state, AppType::Claude, "p1", "  / ".into()).unwrap_err();
        assert_eq!(err.code(), Some("provider.endpoint.url_required"));
    }

    #[test]
    fn unknown_provider_yields_empty_list_and_noop_updates() {
        let state = state_with_provider();
        assert!(get_custom_endpoints(&state, AppType::Claude, "missing")
            .unwrap()
            .is_empty());
        update_endpoint_last_used(&state, AppType::Claude, "missing", "https://x".into()).unwrap();
        // Provider of another app type is not visible.
        assert!(get_custom_endpoints(&state, AppType::Codex, "p1")
            .unwrap()
            .is_empty());
    }

    /// Known bug found by the CCS-132 backfill: `last_used` is written into
    /// the provider meta, but endpoints are stored in `provider_endpoints`
    /// (no `last_used` column), so the value is lost on the next read.
    #[test]
    #[ignore = "known bug: endpoint last_used is not persisted"]
    fn last_used_is_persisted() {
        let state = state_with_provider();
        add_custom_endpoint(&state, AppType::Claude, "p1", "https://a.example".into()).unwrap();
        update_endpoint_last_used(&state, AppType::Claude, "p1", "https://a.example".into())
            .unwrap();
        let ep = get_custom_endpoints(&state, AppType::Claude, "p1").unwrap();
        assert!(ep[0].last_used.is_some());
    }
}
