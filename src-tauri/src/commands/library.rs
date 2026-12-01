//! Subagent and slash-command libraries (AG-06, AG-07).

use std::str::FromStr;

use crate::app_config::AppType;
use crate::database::dao::library::{LibraryItem, LibraryKind, LibraryVersion};
use crate::error::AppError;
use crate::services::library::{self, LibraryEntry, LibraryImportResult};
use crate::store::AppState;

#[tauri::command]
pub async fn list_library_items(
    state: tauri::State<'_, AppState>,
    kind: LibraryKind,
) -> Result<Vec<LibraryEntry>, AppError> {
    library::list(&state.db, kind)
}

#[tauri::command]
pub async fn save_library_item(
    state: tauri::State<'_, AppState>,
    kind: LibraryKind,
    item: LibraryItem,
) -> Result<LibraryItem, AppError> {
    library::upsert(&state.db, kind, item)
}

#[tauri::command]
pub async fn delete_library_item(
    state: tauri::State<'_, AppState>,
    kind: LibraryKind,
    id: String,
) -> Result<(), AppError> {
    library::delete(&state.db, kind, &id)
}

#[tauri::command]
pub async fn set_library_item_enabled(
    state: tauri::State<'_, AppState>,
    kind: LibraryKind,
    id: String,
    app: String,
    enabled: bool,
) -> Result<LibraryItem, AppError> {
    let app = AppType::from_str(&app)?;
    library::set_enabled(&state.db, kind, &id, &app, enabled)
}

#[tauri::command]
pub async fn import_library_items(
    state: tauri::State<'_, AppState>,
    kind: LibraryKind,
    app: String,
) -> Result<LibraryImportResult, AppError> {
    let app = AppType::from_str(&app)?;
    library::import_from_app(&state.db, kind, &app)
}

#[tauri::command]
pub async fn list_library_versions(
    state: tauri::State<'_, AppState>,
    kind: LibraryKind,
    id: String,
) -> Result<Vec<LibraryVersion>, AppError> {
    library::versions(&state.db, kind, &id)
}

#[tauri::command]
pub async fn restore_library_version(
    state: tauri::State<'_, AppState>,
    kind: LibraryKind,
    id: String,
    version_id: i64,
) -> Result<LibraryItem, AppError> {
    library::restore_version(&state.db, kind, &id, version_id)
}

/// Write the item into (or remove it from) a project's folder for `app`.
#[tauri::command]
pub async fn set_library_item_in_project(
    state: tauri::State<'_, AppState>,
    kind: LibraryKind,
    id: String,
    app: String,
    project_dir: String,
    enabled: bool,
) -> Result<(), AppError> {
    let app = AppType::from_str(&app)?;
    library::set_in_project(
        &state.db,
        kind,
        &id,
        &app,
        std::path::Path::new(project_dir.trim()),
        enabled,
    )
}
