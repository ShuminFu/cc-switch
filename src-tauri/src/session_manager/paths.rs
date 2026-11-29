//! Per-provider data directory overrides (PRD §6.3 Path Resolver, CCS-306).

use std::path::PathBuf;

/// Data directory for `provider_id`: the user's override from the session
/// manager settings when set, otherwise `default()`.
pub fn data_dir(provider_id: &str, default: impl FnOnce() -> PathBuf) -> PathBuf {
    let settings = crate::settings::get_session_manager_settings();
    override_dir(provider_id, &settings.data_dirs).unwrap_or_else(default)
}

fn override_dir(
    provider_id: &str,
    overrides: &std::collections::HashMap<String, String>,
) -> Option<PathBuf> {
    overrides
        .get(provider_id)
        .map(|raw| raw.trim())
        .filter(|raw| !raw.is_empty())
        .map(crate::settings::resolve_override_path)
}

/// Validate a user-supplied data directory: must be absolute (or `~`-based)
/// and free of control characters. The directory does not need to exist yet.
pub fn validate_data_dir(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("Data directory contains control characters".to_string());
    }
    let resolved = crate::settings::resolve_override_path(trimmed);
    if !resolved.is_absolute() {
        return Err(format!(
            "Data directory must be an absolute path: {trimmed}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn override_applies_only_to_matching_provider() {
        let mut overrides = HashMap::new();
        overrides.insert("claude".to_string(), "  /data/claude  ".to_string());
        overrides.insert("codex".to_string(), "   ".to_string());
        assert_eq!(
            override_dir("claude", &overrides),
            Some(PathBuf::from("/data/claude"))
        );
        assert_eq!(override_dir("codex", &overrides), None);
        assert_eq!(override_dir("gemini", &overrides), None);
    }

    #[cfg(unix)]
    #[test]
    fn validates_paths() {
        assert!(validate_data_dir("/opt/sessions").is_ok());
        assert!(validate_data_dir("~/sessions").is_ok());
        assert!(validate_data_dir("relative/dir").is_err());
        assert!(validate_data_dir("/tmp/a\nb").is_err());
    }
}
