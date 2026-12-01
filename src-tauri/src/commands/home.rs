//! AX-05: the home overview in one round trip.

use crate::error::AppError;
use crate::services::home_overview::{self, HomeOverview};
use crate::store::AppState;
use tauri::State;

#[tauri::command]
pub async fn get_home_overview(state: State<'_, AppState>) -> Result<HomeOverview, AppError> {
    home_overview::collect(state.db.clone(), &state.proxy_service).await
}
