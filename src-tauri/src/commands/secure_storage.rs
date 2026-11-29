//! Secure storage commands (FEAT-06).

use tauri::State;

use crate::error::AppError;
use crate::secrets::SecretStatus;
use crate::store::AppState;

#[tauri::command]
pub async fn get_secure_storage_status() -> Result<SecretStatus, AppError> {
    Ok(crate::secrets::status())
}

/// Turn keychain storage on (migrate secrets in) or off (write them back as
/// plaintext — also the step to run before downgrading to an older version).
#[tauri::command]
pub async fn set_secure_storage(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<SecretStatus, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), AppError> {
        let mut settings = crate::settings::get_settings();
        settings.secure_storage = Some(enabled);
        if enabled {
            crate::secrets::set_enabled(true);
            db.protect_all_secrets()?;
        } else {
            db.reveal_all_secrets()?;
            crate::secrets::set_enabled(false);
        }
        // Rewrites settings.json with references or plaintext accordingly.
        crate::settings::update_settings(settings)
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))??;
    Ok(crate::secrets::status())
}
