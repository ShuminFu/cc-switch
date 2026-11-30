//! REF-17: format-preserving Codex `config.toml` form edits for the
//! frontend, built on `toml_edit` (see `codex_config::form_fields`).

use crate::codex_config::{
    apply_codex_toml_edits, inspect_codex_toml, CodexTomlEdit, CodexTomlFields,
};

/// Read the provider-form fields from Codex config text.
#[tauri::command]
pub async fn codex_toml_inspect(config_text: String) -> Result<CodexTomlFields, String> {
    inspect_codex_toml(&config_text)
}

/// Apply a batch of field edits to Codex config text, preserving formatting.
#[tauri::command]
pub async fn codex_toml_edit(
    config_text: String,
    edits: Vec<CodexTomlEdit>,
) -> Result<String, String> {
    apply_codex_toml_edits(&config_text, &edits)
}

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![codex_toml_inspect, codex_toml_edit]
}
