//! Review live-config changes before applying a switch (UX-07).
//!
//! The preview runs the *same* writers as the real switch
//! (`write_live_with_common_config`, Hermes model defaults, the per-app MCP
//! projection, OMO config files) inside [`crate::config::capture_writes`], so
//! nothing reaches the disk and the result cannot drift from what the switch
//! would actually write. Secret-looking values are masked in both versions.

use serde::Serialize;

use super::*;

/// One live file the action would create, change or delete.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct LiveFileChange {
    pub path: String,
    /// Current content (secrets masked); `None` when the file does not exist.
    pub before: Option<String>,
    /// Content after the action (secrets masked); `None` when it is deleted.
    pub after: Option<String>,
}

/// What applying an action would do to the live configs.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct LiveChangePreview {
    pub app: String,
    pub provider_id: String,
    /// Proxy takeover owns the live config: a switch only retargets the
    /// proxy and writes no files.
    pub proxy_managed: bool,
    /// Only files whose content would change.
    pub files: Vec<LiveFileChange>,
}

const MASK: &str = "••••";

fn is_secret_name(name: &str) -> bool {
    let k = name.to_ascii_lowercase();
    k.contains("key")
        || k.contains("token")
        || k.contains("secret")
        || k.contains("password")
        || k.contains("passwd")
        || k.contains("credential")
        || k == "authorization"
        || k.ends_with("_auth")
}

/// Short, non-reversible tag so a changed secret still shows up as changed.
fn secret_tag(value: &str) -> String {
    let fp = crate::config::own_writes::fingerprint(value.as_bytes());
    format!("{MASK}{:04x}", fp & 0xffff)
}

/// Mask secret values in JSON, TOML, YAML and `.env` text line by line, so
/// the layout (and therefore the diff) is preserved.
pub fn mask_secrets(text: &str) -> String {
    static LINE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = LINE.get_or_init(|| {
        // indent, optional quote, name, optional quote, separator, value
        regex::Regex::new(
            r#"^(\s*(?:export\s+)?["']?)([A-Za-z0-9_.\-]+)(["']?\s*[:=]\s*)(.*?)(,?\s*)$"#,
        )
        .expect("valid regex")
    });
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let Some(caps) = re.captures(line) else {
            out.push_str(line);
            continue;
        };
        let name = &caps[2];
        let raw = &caps[4];
        let unquoted = raw.trim_matches(|c| c == '"' || c == '\'');
        let is_scalar_text = !raw.is_empty()
            && !raw.starts_with('{')
            && !raw.starts_with('[')
            && !matches!(unquoted, "true" | "false" | "null" | "")
            && unquoted.parse::<f64>().is_err();
        if is_secret_name(name) && is_scalar_text {
            let quote = if raw.starts_with('"') {
                "\""
            } else if raw.starts_with('\'') {
                "'"
            } else {
                ""
            };
            out.push_str(&caps[1]);
            out.push_str(name);
            out.push_str(&caps[3]);
            out.push_str(quote);
            out.push_str(&secret_tag(unquoted));
            out.push_str(quote);
            out.push_str(&caps[5]);
        } else {
            out.push_str(line);
        }
    }
    out
}

fn read_current(path: &std::path::Path) -> Option<String> {
    std::fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Turn captured writes into masked per-file changes, dropping unchanged
/// files and CC Switch's own backup snapshots.
pub(crate) fn changes_from_capture(
    writes: Vec<crate::config::CapturedWrite>,
) -> Vec<LiveFileChange> {
    let backups = crate::config::get_app_config_dir().join("backups");
    writes
        .into_iter()
        .filter(|w| !w.path.starts_with(&backups))
        .filter_map(|w| {
            let before = read_current(&w.path);
            let after = w.after.map(|b| String::from_utf8_lossy(&b).into_owned());
            if before == after {
                return None;
            }
            Some(LiveFileChange {
                path: w.path.display().to_string(),
                before: before.as_deref().map(mask_secrets),
                after: after.as_deref().map(mask_secrets),
            })
        })
        .collect()
}

impl ProviderService {
    /// Dry-run a switch to `id`: which live files would change and how.
    pub fn preview_switch(
        state: &AppState,
        app_type: AppType,
        id: &str,
    ) -> Result<LiveChangePreview, AppError> {
        let providers = state.db.get_all_providers(app_type.as_str())?;
        let provider = providers
            .get(id)
            .ok_or_else(|| AppError::Message(format!("供应商 {id} 不存在")))?
            .clone();
        let mut preview = LiveChangePreview {
            app: app_type.as_str().to_string(),
            provider_id: id.to_string(),
            proxy_managed: false,
            files: Vec::new(),
        };

        let omo_variant = match (&app_type, provider.category.as_deref()) {
            (AppType::OpenCode, Some("omo")) => {
                Some((&crate::services::omo::STANDARD, &crate::services::omo::SLIM))
            }
            (AppType::OpenCode, Some("omo-slim")) => {
                Some((&crate::services::omo::SLIM, &crate::services::omo::STANDARD))
            }
            _ => None,
        };

        if omo_variant.is_none()
            && matches!(
                app_type,
                AppType::Claude | AppType::Codex | AppType::Gemini | AppType::GrokBuild
            )
        {
            let has_backup =
                futures::executor::block_on(state.db.get_live_backup(app_type.as_str()))
                    .ok()
                    .flatten()
                    .is_some();
            if has_backup
                || state
                    .proxy_service
                    .detect_takeover_in_live_config_for_app(&app_type)
            {
                preview.proxy_managed = true;
                return Ok(preview);
            }
        }

        let (result, writes) = crate::config::capture_writes(|| -> Result<(), AppError> {
            if let Some((enable, disable)) = omo_variant {
                crate::services::OmoService::write_config_to_file(state, enable)?;
                let _ = crate::services::OmoService::delete_config_file(disable);
                return Ok(());
            }
            write_live_with_common_config(state.db.as_ref(), &app_type, &provider)?;
            if matches!(app_type, AppType::Hermes) {
                let _ = crate::hermes_config::apply_switch_defaults(
                    &provider.id,
                    &provider.settings_config,
                );
            }
            // Same best-effort MCP re-projection as the real switch.
            let _ = McpService::sync_enabled_for_app(state, &app_type);
            Ok(())
        });
        result?;
        preview.files = changes_from_capture(writes);
        Ok(preview)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

    #[test]
    fn masks_secret_values_but_keeps_layout() {
        let json_text = "{\n  \"env\": {\n    \"ANTHROPIC_AUTH_TOKEN\": \"sk-abc123\",\n    \"ANTHROPIC_BASE_URL\": \"https://x\"\n  }\n}";
        let masked = mask_secrets(json_text);
        assert!(!masked.contains("sk-abc123"));
        assert!(masked.contains("\"ANTHROPIC_BASE_URL\": \"https://x\""));
        assert_eq!(masked.lines().count(), json_text.lines().count());

        let toml_text =
            "model = \"gpt\"\nexperimental_bearer_token = \"tok-1\"\nrequires_openai_auth = true";
        let masked = mask_secrets(toml_text);
        assert!(!masked.contains("tok-1"));
        assert!(masked.contains("requires_openai_auth = true"));

        let env_text = "GEMINI_API_KEY=AIzaSecret\nGOOGLE_GEMINI_BASE_URL=https://g";
        let masked = mask_secrets(env_text);
        assert!(!masked.contains("AIzaSecret"));
        assert!(masked.contains("GOOGLE_GEMINI_BASE_URL=https://g"));
    }

    #[test]
    fn different_secrets_mask_differently() {
        let a = mask_secrets("API_KEY=one");
        let b = mask_secrets("API_KEY=two");
        assert_ne!(a, b);
        assert_eq!(a, mask_secrets("API_KEY=one"));
    }

    struct Home {
        _dir: tempfile::TempDir,
        old: Option<std::ffi::OsString>,
    }
    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { _dir: dir, old }
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            match self.old.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn claude(id: &str, token: &str, url: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": token, "ANTHROPIC_BASE_URL": url}}),
            None,
        )
    }

    #[test]
    #[serial]
    fn preview_matches_the_real_switch_and_writes_nothing() {
        let _home = Home::new();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        let a = claude("a", "sk-aaaa", "https://a.example");
        let b = claude("b", "sk-bbbb", "https://b.example");
        ProviderService::add(&state, AppType::Claude, a, false).unwrap();
        ProviderService::add(&state, AppType::Claude, b, false).unwrap();
        ProviderService::switch(&state, AppType::Claude, "a").unwrap();
        let path = crate::config::get_claude_settings_path();
        let before = std::fs::read_to_string(&path).unwrap();

        let preview = ProviderService::preview_switch(&state, AppType::Claude, "b").unwrap();
        assert!(!preview.proxy_managed);
        // Nothing was written.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        let file = preview
            .files
            .iter()
            .find(|f| f.path == path.display().to_string())
            .expect("settings.json in preview");
        let after = file.after.as_deref().unwrap();
        assert!(after.contains("https://b.example"));
        assert!(!after.contains("sk-bbbb"), "secrets are masked");
        assert!(!file.before.as_deref().unwrap().contains("sk-aaaa"));

        // The real switch writes exactly what the preview showed (no drift).
        ProviderService::switch(&state, AppType::Claude, "b").unwrap();
        let real = std::fs::read_to_string(&path).unwrap();
        assert_eq!(mask_secrets(&real), after);

        // Previewing the current provider shows no changes.
        let again = ProviderService::preview_switch(&state, AppType::Claude, "b").unwrap();
        assert!(again
            .files
            .iter()
            .all(|f| f.path != path.display().to_string()));
    }

    #[test]
    #[serial]
    fn preview_of_unknown_provider_fails() {
        let _home = Home::new();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        assert!(ProviderService::preview_switch(&state, AppType::Claude, "nope").is_err());
    }
}
