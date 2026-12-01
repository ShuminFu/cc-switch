//! Signed team bundle commands (CCS-723).

use tauri::State;

use crate::services::team_bundle::{
    self, BundleSelection, SigningKeyInfo, TeamBundleImportResult, TeamBundlePreview,
};
use crate::store::AppState;

#[tauri::command]
pub fn get_bundle_signing_key() -> Option<SigningKeyInfo> {
    team_bundle::signing_key()
}

#[tauri::command]
pub fn generate_bundle_signing_key() -> Result<SigningKeyInfo, String> {
    team_bundle::generate_signing_key().map_err(|e| e.to_string())
}

/// Signs the selection and writes it to `path`.
#[tauri::command]
pub fn export_team_bundle(
    state: State<'_, AppState>,
    path: String,
    name: String,
    selection: BundleSelection,
    include_secrets: bool,
) -> Result<SigningKeyInfo, String> {
    team_bundle::export_to_file(&state, &path, &name, &selection, include_secrets)
        .map_err(|e| e.to_string())
}

/// Verifies the bundle at `path` and describes it for review.
#[tauri::command]
pub fn preview_team_bundle(path: String) -> Result<TeamBundlePreview, String> {
    team_bundle::read_file(&path)
        .and_then(|signed| team_bundle::preview(&signed))
        .map_err(|e| e.to_string())
}

/// Imports the reviewed selection of the bundle at `path`.
#[tauri::command]
pub fn import_team_bundle(
    state: State<'_, AppState>,
    path: String,
    selection: BundleSelection,
    trust_signer: bool,
    allow_unusual_env: bool,
) -> Result<TeamBundleImportResult, String> {
    team_bundle::read_file(&path)
        .and_then(|signed| {
            team_bundle::import(&state, &signed, &selection, trust_signer, allow_unusual_env)
        })
        .map_err(|e| e.to_string())
}
