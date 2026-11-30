//! Roll back to the version kept before the last update (PL-10).

use tauri::{AppHandle, State};

use crate::error::AppError;
use crate::services::rollback::{self, InstallKind, RollbackInfo, RollbackManifest};
use crate::store::AppState;

/// The saved previous version, and whether the database allows going back.
#[tauri::command]
pub async fn get_rollback_info(
    state: State<'_, AppState>,
) -> Result<Option<RollbackInfo>, AppError> {
    let current = state.db.user_version()?;
    Ok(rollback::info(&rollback::rollback_dir(), current))
}

fn relaunch(manifest: &RollbackManifest) -> std::io::Result<()> {
    let mut cmd = match manifest.kind {
        InstallKind::MacApp => {
            let mut c = std::process::Command::new("open");
            c.arg("-n").arg(&manifest.install_path);
            c
        }
        InstallKind::AppImage => std::process::Command::new(&manifest.install_path),
        InstallKind::WindowsDir => {
            let exe_name = std::env::current_exe()?
                .file_name()
                .map(|n| n.to_os_string())
                .unwrap_or_default();
            std::process::Command::new(manifest.install_path.join(exe_name))
        }
    };
    cmd.spawn().map(|_| ())
}

/// Put the previous version back and start it. Refuses (and changes
/// nothing) when the database is newer than that version can read.
#[tauri::command]
pub async fn rollback_to_previous_version(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, AppError> {
    let current = state.db.user_version()?;
    let manifest = tauri::async_runtime::spawn_blocking(move || {
        rollback::restore(&rollback::rollback_dir(), current)
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))??;
    log::info!("[rollback] restored v{}, restarting", manifest.version);
    crate::save_window_state_before_exit(&app);
    crate::cleanup_before_exit(&app).await;
    crate::remove_tray_icon_before_exit(&app);
    crate::destroy_single_instance_lock(&app);
    if let Err(e) = relaunch(&manifest) {
        log::error!("[rollback] restored, but the old version could not be started: {e}");
    }
    std::process::exit(0);
}
