//! Inbound API keys of the local proxy (CCS-711).

use crate::error::AppError;
use crate::proxy::inbound_keys::{self, CreatedInboundKey, InboundKeyInput, InboundKeyView};
use crate::store::AppState;
use tauri::State;

/// Every inbound key with today's and this month's usage.
#[tauri::command]
pub fn list_inbound_keys(state: State<'_, AppState>) -> Result<Vec<InboundKeyView>, AppError> {
    inbound_keys::list_views(&state.db)
}

/// Creates a key; the returned secret is shown once and never stored.
#[tauri::command]
pub fn create_inbound_key(
    state: State<'_, AppState>,
    input: InboundKeyInput,
) -> Result<CreatedInboundKey, AppError> {
    inbound_keys::create(&state.db, &input)
}

/// Updates name, budgets, allowed models and the enabled flag of a key.
#[tauri::command]
pub fn update_inbound_key(
    state: State<'_, AppState>,
    id: String,
    input: InboundKeyInput,
) -> Result<InboundKeyView, AppError> {
    inbound_keys::update(&state.db, &id, &input)
}

#[tauri::command]
pub fn delete_inbound_key(state: State<'_, AppState>, id: String) -> Result<bool, AppError> {
    inbound_keys::delete(&state.db, &id)
}

/// Gives a key a new secret; the previous one keeps working for
/// `grace_minutes` (CCS-1308). The new secret is shown once.
#[tauri::command]
pub fn rotate_inbound_key(
    state: State<'_, AppState>,
    id: String,
    grace_minutes: u32,
) -> Result<CreatedInboundKey, AppError> {
    inbound_keys::rotate(&state.db, &id, grace_minutes)
}

/// Replaces the Claude Desktop gateway token and rewrites the Claude Desktop
/// profile when it uses the proxy (CCS-910). Returns whether it was
/// rewritten.
#[tauri::command]
pub fn rotate_claude_desktop_gateway_token(state: State<'_, AppState>) -> Result<bool, AppError> {
    crate::claude_desktop_config::rotate_gateway_token(&state.db)
}
