//! Budget hard-limit enforcement switch (PRODUCT-05).

use tauri::AppHandle;

use super::timed_blocking_with_state;
use crate::error::AppError;
use crate::services::budget;

/// Whether the proxy should block requests to providers over their budget limit.
#[tauri::command]
#[specta::specta]
pub async fn get_budget_enforcement(handle: AppHandle) -> Result<bool, AppError> {
    timed_blocking_with_state("get_budget_enforcement", handle, |state| {
        budget::is_enforcement_enabled(&state.db)
    })
    .await
}

/// Turn budget hard-limit enforcement on or off.
#[tauri::command]
#[specta::specta]
pub async fn set_budget_enforcement(handle: AppHandle, enabled: bool) -> Result<bool, AppError> {
    timed_blocking_with_state("set_budget_enforcement", handle, move |state| {
        budget::set_enforcement_enabled(&state.db, enabled)?;
        Ok(enabled)
    })
    .await
}
