//! App registry exposed to the frontend (REF-01).

use serde::Serialize;

use crate::app_adapter::{adapters, AppCapabilities};

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub id: &'static str,
    pub aliases: Vec<&'static str>,
    pub capabilities: AppCapabilities,
}

/// Supported apps with their capabilities, in display order.
#[tauri::command]
pub fn get_app_capabilities() -> Vec<AppInfo> {
    adapters()
        .map(|a| {
            debug_assert_eq!(a.app().as_str(), a.id());
            AppInfo {
                id: a.id(),
                aliases: a.aliases().to_vec(),
                capabilities: a.capabilities(),
            }
        })
        .collect()
}
