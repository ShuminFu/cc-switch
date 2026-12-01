//! Transactional Gemini live write (CCS-411).

use super::*;

/// Write Gemini live configuration with authentication handling
///
/// CCS-411: `.env`, `settings.json` (provider `config` + the auth
/// `selectedType`) and the record of provider-written settings keys are
/// computed in memory first, then written as one unit: if any write fails the
/// files are restored to their previous contents.
/// - `settings.json` is read JSONC-tolerantly; if it does not parse the
///   switch stops instead of replacing it with `{}`.
/// - The provider `config` is deep-merged; keys the previous provider wrote
///   (tracked in a sidecar) are removed first.
/// - `settings.json` and `.env` keep comments and order; `.env` values with
///   control characters are rejected.
pub(crate) fn write_gemini_live(provider: &Provider) -> Result<(), AppError> {
    use crate::gemini_config::{
        gemini_provider_keys_path, get_gemini_env_path, get_gemini_settings_path, json_leaf_paths,
        json_to_env, load_gemini_provider_paths, parse_gemini_settings,
        read_gemini_settings_source, remove_json_leaf, render_gemini_env,
        render_gemini_provider_paths, render_gemini_settings, set_selected_type,
        validate_gemini_settings_strict, write_gemini_env_text, GEMINI_SELECTED_TYPE_API_KEY,
        GEMINI_SELECTED_TYPE_OAUTH,
    };

    // One-time auth type detection to avoid repeated detection
    let auth_type = detect_gemini_auth_type(provider);
    if !matches!(auth_type, GeminiAuthType::GoogleOfficial) {
        // API Key mode -- require GEMINI_API_KEY
        validate_gemini_settings_strict(&provider.settings_config)?;
    }

    let env_map = json_to_env(&provider.settings_config)?;
    let env_text = render_gemini_env(&env_map)?;

    // config: object → deep-merged into settings.json; null / absent → the
    // provider contributes no settings keys.
    let provider_config = match provider.settings_config.get("config") {
        Some(Value::Object(map)) => Some(Value::Object(map.clone())),
        Some(Value::Null) | None => None,
        Some(_) => {
            return Err(AppError::localized(
                "gemini.validation.invalid_config",
                "Gemini 配置格式错误: config 必须是对象或 null",
                "Gemini config invalid: config must be an object or null",
            ));
        }
    };

    let settings_source = read_gemini_settings_source()?;
    let mut settings = match settings_source.as_deref() {
        Some(source) => parse_gemini_settings(source)?,
        None => json!({}),
    };
    for path in load_gemini_provider_paths() {
        remove_json_leaf(&mut settings, &path);
    }
    let provider_paths = match &provider_config {
        Some(config) => {
            json_deep_merge(&mut settings, config);
            json_leaf_paths(config)
        }
        None => Vec::new(),
    };
    let selected_type = match auth_type {
        GeminiAuthType::GoogleOfficial => GEMINI_SELECTED_TYPE_OAUTH,
        GeminiAuthType::Packycode | GeminiAuthType::Generic => GEMINI_SELECTED_TYPE_API_KEY,
    };
    set_selected_type(&mut settings, selected_type);
    let settings_text = render_gemini_settings(settings_source.as_deref(), &settings)?;
    let paths_text = render_gemini_provider_paths(&provider_paths)?;

    let settings_path = get_gemini_settings_path();
    let keys_path = gemini_provider_keys_path();
    let snapshot = crate::config::FilesSnapshot::capture(&[
        get_gemini_env_path(),
        settings_path.clone(),
        keys_path.clone(),
    ])?;
    let write_all = || -> Result<(), AppError> {
        gemini_write_fault_point(1)?;
        write_gemini_env_text(&env_text)?;
        gemini_write_fault_point(2)?;
        if settings_source.as_deref() != Some(settings_text.as_str()) {
            crate::config::write_text_file(&settings_path, &settings_text)?;
        }
        gemini_write_fault_point(3)?;
        crate::config::write_text_file(&keys_path, &paths_text)?;
        Ok(())
    };
    if let Err(err) = write_all() {
        if let Err(restore_err) = snapshot.restore() {
            return Err(AppError::Message(format!(
                "{err}; restoring the Gemini config files also failed: {restore_err}"
            )));
        }
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Test hook: make step N of `write_gemini_live`'s write sequence fail.
    pub(crate) static GEMINI_WRITE_FAIL_AT: std::cell::Cell<Option<u8>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) fn gemini_write_fault_point(step: u8) -> Result<(), AppError> {
    if GEMINI_WRITE_FAIL_AT.with(|fail| fail.get()) == Some(step) {
        return Err(AppError::Message(format!(
            "injected failure at Gemini write step {step}"
        )));
    }
    Ok(())
}

#[cfg(not(test))]
#[inline(always)]
pub(super) fn gemini_write_fault_point(_step: u8) -> Result<(), AppError> {
    Ok(())
}
