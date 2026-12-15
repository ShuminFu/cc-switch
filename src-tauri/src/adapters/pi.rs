//! Pi (additive): `<pi agent dir>/models.json` — explicit provider entries.
//!
//! Pi providers are owned by the dedicated Pi provider service
//! (`services::provider::pi`): it maps provider ids to Pi provider keys,
//! guards models.json with a revision check and never touches Pi's own login
//! or default-model state in `settings.json`. The adapter therefore only
//! answers read-only questions (paths, "is this provider in the live file")
//! and refuses the generic snapshot read/write paths, exactly as the
//! pre-adapter `match` arms did (CCS-021). Pi has no MCP projection and no
//! proxy takeover.

use std::path::PathBuf;

use serde_json::Value;

use super::{AdapterCapabilities, AppAdapter, CommonConfigShape, WriteMode};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::pi_config;
use crate::provider::Provider;

pub(super) struct PiAdapter;

impl AppAdapter for PiAdapter {
    fn app(&self) -> AppType {
        AppType::Pi
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            mode: WriteMode::Additive,
            generic_live_read: false,
            mcp: false,
            proxy_takeover: false,
            common_config: CommonConfigShape::None,
        }
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        match pi_config::get_pi_models_path() {
            Ok(path) => vec![path],
            Err(err) => {
                log::warn!("Pi models.json path is unavailable: {err}");
                Vec::new()
            }
        }
    }

    fn read_live(&self) -> Result<Value, AppError> {
        Err(AppError::InvalidInput(
            "Pi providers are read from Pi's native models file".to_string(),
        ))
    }

    fn write_live(&self, _provider: &Provider) -> Result<(), AppError> {
        Err(AppError::InvalidInput(
            "Pi providers use the Pi provider service".to_string(),
        ))
    }

    fn live_has_provider(&self, provider_id: &str) -> Result<bool, AppError> {
        pi_config::pi_provider_exists(provider_id)
    }

    fn remove_provider_from_live(&self, _provider_id: &str) -> Result<(), AppError> {
        Err(AppError::InvalidInput(
            "Pi providers use the Pi provider service".to_string(),
        ))
    }
}
