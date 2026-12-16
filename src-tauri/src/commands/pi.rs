use super::{timed_blocking, timed_blocking_with_state};
use crate::provider::UsageScript;
use crate::services::pi_state::{PiCurrentState, PiStateService};
use crate::services::ProviderService;
use crate::session_manager::providers::pi::PiSessionDiscovery;
use tauri::AppHandle;

#[tauri::command]
pub(crate) async fn get_pi_current_state(handle: AppHandle) -> Result<PiCurrentState, String> {
    timed_blocking_with_state("get_pi_current_state", handle, |state| {
        PiStateService::current(state).map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn update_pi_provider_usage_script(
    handle: AppHandle,
    id: String,
    #[allow(non_snake_case)] usageScript: UsageScript,
) -> Result<bool, String> {
    timed_blocking_with_state("update_pi_provider_usage_script", handle, move |state| {
        ProviderService::update_pi_usage_script(state, &id, usageScript)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn get_pi_session_discovery() -> Result<PiSessionDiscovery, String> {
    timed_blocking("get_pi_session_discovery", || {
        Ok(crate::session_manager::providers::pi::session_discovery())
    })
    .await
}
