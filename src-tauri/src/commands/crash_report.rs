//! Crash reporting commands (SR-04): preview, opt-in upload, copy diagnostics.

use crate::error::AppError;
use crate::services::crash_report::{self, CrashReportPreview};

fn current_report() -> crash_report::CrashReport {
    crash_report::build_report(&crate::panic_hook::read_crash_log())
}

/// The exact payload an upload would send, and whether upload is on.
#[tauri::command]
pub async fn get_crash_report_preview() -> Result<CrashReportPreview, AppError> {
    let report = current_report();
    let settings = crate::settings::get_settings();
    Ok(CrashReportPreview {
        payload: crash_report::payload(&report),
        crash_count: report.crashes.len() as u32,
        enabled: settings.crash_report_upload == Some(true),
        endpoint: settings.crash_report_endpoint.clone(),
    })
}

/// Upload the previewed `payload` (verbatim) to the configured endpoint.
/// Refused unless the user turned upload on.
#[tauri::command]
pub async fn send_crash_report(payload: String) -> Result<(), AppError> {
    let settings = crate::settings::get_settings();
    crash_report::send(&settings, &payload).await
}

/// Redacted Markdown for a bug report ("Copy diagnostics").
#[tauri::command]
pub async fn get_crash_diagnostics() -> Result<String, AppError> {
    let status = crate::secrets::status();
    let storage = if status.active() {
        "keychain"
    } else if status.available {
        "plaintext (disabled)"
    } else {
        "plaintext (no keychain)"
    };
    Ok(crash_report::diagnostics_text(&current_report(), storage))
}
