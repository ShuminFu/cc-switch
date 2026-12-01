//! Managed / enterprise settings detection (CCS-719).
//!
//! Claude Code, Codex and Gemini CLI read a system-wide settings file that an
//! administrator (or MDM) controls and that takes precedence over the user
//! files CC Switch writes. A provider switch whose keys are overridden there
//! silently has no effect, so we:
//!
//! * look for the documented managed files of each CLI on the current OS
//!   ([`locations`]);
//! * report which *keys* they set (never the values: they may hold secrets);
//! * add a `managed_settings_override:` warning to a switch when the managed
//!   file overrides a key of the provider being written
//!   ([`switch_warnings`]);
//! * let the UI show a "managed by your organisation" badge
//!   ([`overrides_for_providers`]).
//!
//! Known locations (vendor documentation):
//!
//! | CLI | macOS | Linux | Windows |
//! | --- | --- | --- | --- |
//! | Claude Code | `/Library/Application Support/ClaudeCode/managed-settings.json` | `/etc/claude-code/managed-settings.json` | `%ProgramFiles%\ClaudeCode\managed-settings.json`, `%ProgramData%\ClaudeCode\managed-settings.json` |
//! | Codex | `/etc/codex/managed_config.toml` | `/etc/codex/managed_config.toml` | `%USERPROFILE%\.codex\managed_config.toml` |
//! | Gemini CLI | `/Library/Application Support/GeminiCli/settings.json` | `/etc/gemini-cli/settings.json` | `%ProgramData%\gemini-cli\settings.json` |
//!
//! Gemini CLI also honours `GEMINI_CLI_SYSTEM_SETTINGS_PATH`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::app_config::AppType;
use crate::provider::Provider;

/// Prefix of the switch warning; the frontend shows a dedicated toast for it.
pub const SWITCH_WARNING_PREFIX: &str = "managed_settings_override:";

/// Operating systems with distinct managed locations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Mac,
    Linux,
    Windows,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

/// File format of a managed settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "ManagedFileFormat"))]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Json,
    Toml,
}

/// Where a managed path starts.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Anchor {
    /// The filesystem root (`/`).
    Root,
    /// A Windows directory from an environment variable, with its default.
    WinDir {
        var: &'static str,
        default: &'static str,
    },
    /// An absolute path taken verbatim from an environment variable.
    EnvPath(String),
}

/// One candidate managed settings file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub app: AppType,
    pub format: Format,
    anchor: Anchor,
    segments: Vec<&'static str>,
}

impl Location {
    fn new(app: AppType, format: Format, anchor: Anchor, segments: &[&'static str]) -> Self {
        Self {
            app,
            format,
            anchor,
            segments: segments.to_vec(),
        }
    }

    /// The real path on this machine, or — when `root` is given — the same
    /// path re-rooted below `root` (test fixtures).
    pub fn resolve(&self, root: Option<&Path>, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
        let mut path = match (&self.anchor, root) {
            (Anchor::EnvPath(p), None) => return PathBuf::from(p),
            (Anchor::EnvPath(p), Some(root)) => {
                return root.join(p.trim_start_matches(['/', '\\']));
            }
            (Anchor::Root, None) => PathBuf::from("/"),
            (Anchor::Root, Some(root)) => root.to_path_buf(),
            (Anchor::WinDir { var, default }, None) => {
                PathBuf::from(env(var).unwrap_or_else(|| default.to_string()))
            }
            // Fixtures: `C:\Program Files` becomes `<root>/Program Files`.
            (Anchor::WinDir { var, default }, Some(root)) => {
                let dir = env(var).unwrap_or_else(|| default.to_string());
                let rel = dir
                    .split_once(":\\")
                    .map(|(_, rest)| rest.to_string())
                    .unwrap_or(dir);
                rel.split(['\\', '/'])
                    .filter(|s| !s.is_empty())
                    .fold(root.to_path_buf(), |acc, seg| acc.join(seg))
            }
        };
        for seg in &self.segments {
            path.push(seg);
        }
        path
    }
}

/// Every managed location CC Switch knows for `os`.
pub fn locations(os: Os, env: &dyn Fn(&str) -> Option<String>) -> Vec<Location> {
    use Anchor::*;
    use AppType::*;
    let program_files = WinDir {
        var: "ProgramFiles",
        default: "C:\\Program Files",
    };
    let program_data = WinDir {
        var: "ProgramData",
        default: "C:\\ProgramData",
    };
    let user_profile = WinDir {
        var: "USERPROFILE",
        default: "C:\\Users\\Default",
    };
    let mut out = match os {
        Os::Mac => vec![
            Location::new(
                Claude,
                Format::Json,
                Root,
                &[
                    "Library",
                    "Application Support",
                    "ClaudeCode",
                    "managed-settings.json",
                ],
            ),
            Location::new(
                Codex,
                Format::Toml,
                Root,
                &["etc", "codex", "managed_config.toml"],
            ),
            Location::new(
                Gemini,
                Format::Json,
                Root,
                &[
                    "Library",
                    "Application Support",
                    "GeminiCli",
                    "settings.json",
                ],
            ),
        ],
        Os::Linux => vec![
            Location::new(
                Claude,
                Format::Json,
                Root,
                &["etc", "claude-code", "managed-settings.json"],
            ),
            Location::new(
                Codex,
                Format::Toml,
                Root,
                &["etc", "codex", "managed_config.toml"],
            ),
            Location::new(
                Gemini,
                Format::Json,
                Root,
                &["etc", "gemini-cli", "settings.json"],
            ),
        ],
        Os::Windows => vec![
            Location::new(
                Claude,
                Format::Json,
                program_files,
                &["ClaudeCode", "managed-settings.json"],
            ),
            Location::new(
                Claude,
                Format::Json,
                program_data.clone(),
                &["ClaudeCode", "managed-settings.json"],
            ),
            Location::new(
                Codex,
                Format::Toml,
                user_profile,
                &[".codex", "managed_config.toml"],
            ),
            Location::new(
                Gemini,
                Format::Json,
                program_data,
                &["gemini-cli", "settings.json"],
            ),
        ],
    };
    if let Some(custom) = env("GEMINI_CLI_SYSTEM_SETTINGS_PATH").filter(|p| !p.trim().is_empty()) {
        // The override replaces the default Gemini location.
        out.retain(|l| l.app != Gemini);
        out.push(Location::new(Gemini, Format::Json, EnvPath(custom), &[]));
    }
    out
}

/// A managed settings file that exists, with the keys it sets.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ManagedSource {
    pub app: String,
    pub path: String,
    pub format: Format,
    /// Dotted key paths (e.g. `env.ANTHROPIC_BASE_URL`); values are omitted.
    pub keys: Vec<String>,
    /// Set when the file exists but could not be parsed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub error: Option<String>,
}

fn parse_keys(format: Format, text: &str) -> Result<Vec<String>, String> {
    let value: Value = match format {
        Format::Json => serde_json::from_str(text).map_err(|e| e.to_string())?,
        Format::Toml => {
            let parsed: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
            serde_json::to_value(parsed).map_err(|e| e.to_string())?
        }
    };
    let mut keys = BTreeSet::new();
    flatten_keys(&value, "", &mut keys);
    Ok(keys.into_iter().collect())
}

/// Leaf key paths of a JSON document (objects are descended, everything
/// else — including arrays — is a leaf).
fn flatten_keys(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) if !map.is_empty() || prefix.is_empty() => {
            for (k, v) in map {
                let path = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_keys(v, &path, out);
            }
        }
        _ if !prefix.is_empty() => {
            out.insert(prefix.to_string());
        }
        _ => {}
    }
}

/// Detect managed files for `os`, re-rooted under `root` when given.
pub fn detect_with(
    os: Os,
    root: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Vec<ManagedSource> {
    locations(os, env)
        .into_iter()
        .filter_map(|loc| {
            let path = loc.resolve(root, env);
            if !path.is_file() {
                return None;
            }
            let (keys, error) = match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| parse_keys(loc.format, &text))
            {
                Ok(keys) => (keys, None),
                Err(e) => (Vec::new(), Some(e)),
            };
            Some(ManagedSource {
                app: loc.app.as_str().to_string(),
                path: path.display().to_string(),
                format: loc.format,
                keys,
                error,
            })
        })
        .collect()
}

/// Managed files on this machine. Under `CC_SWITCH_TEST_HOME` the lookup is
/// re-rooted to `<test home>/managed-root` so tests never see the host's
/// real policy files.
pub fn detect() -> Vec<ManagedSource> {
    let env = |k: &str| std::env::var(k).ok();
    match std::env::var_os("CC_SWITCH_TEST_HOME") {
        Some(home) => detect_with(
            Os::current(),
            Some(&PathBuf::from(home).join("managed-root")),
            &env,
        ),
        None => detect_with(Os::current(), None, &env),
    }
}

/// Key paths a provider writes into the live settings of `app`; the
/// per-app extraction is an `AppAdapter` capability (CCS-608).
pub fn provider_keys(app: &AppType, settings_config: &Value) -> Vec<String> {
    crate::services::provider::adapters::adapter_for(app)
        .managed_settings_keys()
        .map(|extract| extract(settings_config))
        .unwrap_or_default()
}

/// Claude: the whole provider `settings_config` is the live settings.json.
pub(crate) fn claude_provider_keys(settings_config: &Value) -> Vec<String> {
    let mut keys = BTreeSet::new();
    flatten_keys(settings_config, "", &mut keys);
    keys.into_iter().collect()
}

/// Codex: keys of the provider's `config.toml` text.
pub(crate) fn codex_provider_keys(settings_config: &Value) -> Vec<String> {
    let mut keys = BTreeSet::new();
    if let Some(text) = settings_config.get("config").and_then(Value::as_str) {
        if let Ok(parsed) = parse_keys(Format::Toml, text) {
            keys.extend(parsed);
        }
    }
    keys.into_iter().collect()
}

/// Gemini: keys of the provider's `config` object (settings.json).
pub(crate) fn gemini_provider_keys(settings_config: &Value) -> Vec<String> {
    let mut keys = BTreeSet::new();
    if let Some(config) = settings_config.get("config") {
        flatten_keys(config, "", &mut keys);
    }
    keys.into_iter().collect()
}

/// True when the managed key `managed` overrides the provider key `ours`
/// (same path, or one contains the other).
fn overlaps(managed: &str, ours: &str) -> bool {
    managed == ours
        || ours.starts_with(&format!("{managed}."))
        || managed.starts_with(&format!("{ours}."))
}

/// Managed keys of `sources` that override keys of the provider.
pub fn overridden_keys(
    app: &AppType,
    settings_config: &Value,
    sources: &[ManagedSource],
) -> Vec<(String, Vec<String>)> {
    let ours = provider_keys(app, settings_config);
    sources
        .iter()
        .filter(|s| s.app == app.as_str())
        .filter_map(|s| {
            let hit: Vec<String> = s
                .keys
                .iter()
                .filter(|m| ours.iter().any(|o| overlaps(m, o)))
                .cloned()
                .collect();
            (!hit.is_empty()).then(|| (s.path.clone(), hit))
        })
        .collect()
}

/// Warnings appended to a provider switch: one per managed file overriding a
/// key of the provider, as `managed_settings_override:<path>|<k1>,<k2>`.
pub fn switch_warnings_with(
    app: &AppType,
    provider: &Provider,
    sources: &[ManagedSource],
) -> Vec<String> {
    overridden_keys(app, &provider.settings_config, sources)
        .into_iter()
        .map(|(path, keys)| format!("{SWITCH_WARNING_PREFIX}{path}|{}", keys.join(",")))
        .collect()
}

pub fn switch_warnings(app: &AppType, provider: &Provider) -> Vec<String> {
    if crate::services::provider::adapters::adapter_for(app)
        .managed_settings_keys()
        .is_none()
    {
        return Vec::new();
    }
    switch_warnings_with(app, provider, &detect())
}

/// Managed files of one app plus, per provider id, the keys they override.
#[derive(Debug, Clone, Serialize, Default)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ManagedOverview {
    pub sources: Vec<ManagedSource>,
    pub provider_overrides: std::collections::BTreeMap<String, Vec<String>>,
}

pub fn overrides_for_providers<'a>(
    app: &AppType,
    providers: impl IntoIterator<Item = &'a Provider>,
    sources: Vec<ManagedSource>,
) -> ManagedOverview {
    let sources: Vec<ManagedSource> = sources
        .into_iter()
        .filter(|s| s.app == app.as_str())
        .collect();
    let mut provider_overrides = std::collections::BTreeMap::new();
    for provider in providers {
        let keys: BTreeSet<String> = overridden_keys(app, &provider.settings_config, &sources)
            .into_iter()
            .flat_map(|(_, keys)| keys)
            .collect();
        if !keys.is_empty() {
            provider_overrides.insert(provider.id.clone(), keys.into_iter().collect());
        }
    }
    ManagedOverview {
        sources,
        provider_overrides,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    fn write(path: &Path, content: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    const CLAUDE_MANAGED: &str =
        r#"{"env":{"ANTHROPIC_BASE_URL":"https://gw.corp","DISABLE_TELEMETRY":"1"},"model":"x"}"#;
    const CODEX_MANAGED: &str =
        "model_provider = \"corp\"\n[model_providers.corp]\nbase_url = \"https://gw.corp/v1\"\n";
    const GEMINI_MANAGED: &str = r#"{"security":{"auth":{"selectedType":"gemini-api-key"}}}"#;

    /// Fixture per OS: each documented path, re-rooted under a temp dir.
    fn fixture(os: Os, files: &[(&[&str], &str)]) -> (tempfile::TempDir, Vec<ManagedSource>) {
        let dir = tempfile::tempdir().unwrap();
        for (segments, content) in files {
            let path = segments
                .iter()
                .fold(dir.path().to_path_buf(), |acc, s| acc.join(s));
            write(&path, content);
        }
        let found = detect_with(os, Some(dir.path()), &no_env);
        (dir, found)
    }

    fn by_app<'a>(found: &'a [ManagedSource], app: &str) -> Vec<&'a ManagedSource> {
        found.iter().filter(|s| s.app == app).collect()
    }

    #[test]
    fn macos_fixture_paths() {
        let (_dir, found) = fixture(
            Os::Mac,
            &[
                (
                    &[
                        "Library",
                        "Application Support",
                        "ClaudeCode",
                        "managed-settings.json",
                    ],
                    CLAUDE_MANAGED,
                ),
                (&["etc", "codex", "managed_config.toml"], CODEX_MANAGED),
                (
                    &[
                        "Library",
                        "Application Support",
                        "GeminiCli",
                        "settings.json",
                    ],
                    GEMINI_MANAGED,
                ),
            ],
        );
        assert_eq!(found.len(), 3, "{found:?}");
        let claude = by_app(&found, "claude")[0];
        assert!(claude
            .path
            .ends_with("Library/Application Support/ClaudeCode/managed-settings.json"));
        assert_eq!(
            claude.keys,
            vec!["env.ANTHROPIC_BASE_URL", "env.DISABLE_TELEMETRY", "model"]
        );
        let codex = by_app(&found, "codex")[0];
        assert_eq!(codex.format, Format::Toml);
        assert_eq!(
            codex.keys,
            vec!["model_provider", "model_providers.corp.base_url"]
        );
        assert_eq!(
            by_app(&found, "gemini")[0].keys,
            vec!["security.auth.selectedType"]
        );
    }

    #[test]
    fn linux_fixture_paths() {
        let (_dir, found) = fixture(
            Os::Linux,
            &[
                (
                    &["etc", "claude-code", "managed-settings.json"],
                    CLAUDE_MANAGED,
                ),
                (&["etc", "codex", "managed_config.toml"], CODEX_MANAGED),
                (&["etc", "gemini-cli", "settings.json"], GEMINI_MANAGED),
            ],
        );
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(by_app(&found, "claude")[0]
            .path
            .ends_with("etc/claude-code/managed-settings.json"));
        assert!(by_app(&found, "gemini")[0]
            .path
            .ends_with("etc/gemini-cli/settings.json"));
    }

    #[test]
    fn windows_fixture_paths() {
        let (_dir, found) = fixture(
            Os::Windows,
            &[
                (
                    &["Program Files", "ClaudeCode", "managed-settings.json"],
                    CLAUDE_MANAGED,
                ),
                (
                    &["ProgramData", "ClaudeCode", "managed-settings.json"],
                    r#"{"permissions":{"deny":["Bash"]}}"#,
                ),
                (
                    &["Users", "Default", ".codex", "managed_config.toml"],
                    CODEX_MANAGED,
                ),
                (
                    &["ProgramData", "gemini-cli", "settings.json"],
                    GEMINI_MANAGED,
                ),
            ],
        );
        assert_eq!(by_app(&found, "claude").len(), 2, "{found:?}");
        assert_eq!(by_app(&found, "codex").len(), 1);
        assert_eq!(by_app(&found, "gemini").len(), 1);
    }

    #[test]
    fn windows_dirs_follow_environment() {
        let env: HashMap<&str, &str> = HashMap::from([("ProgramData", "D:\\Policies")]);
        let lookup = |k: &str| env.get(k).map(|v| v.to_string());
        let paths: Vec<String> = locations(Os::Windows, &lookup)
            .iter()
            .map(|l| l.resolve(None, &lookup).display().to_string())
            .collect();
        assert!(paths
            .iter()
            .any(|p| p.starts_with("D:\\Policies") && p.contains("gemini-cli")));
        assert!(paths
            .iter()
            .any(|p| p.starts_with("C:\\Program Files") && p.contains("ClaudeCode")));
    }

    #[test]
    fn gemini_system_settings_env_override() {
        let dir = tempfile::tempdir().unwrap();
        let custom = dir.path().join("policy").join("gemini.json");
        write(&custom, GEMINI_MANAGED);
        let custom_str = custom.display().to_string();
        let lookup = |k: &str| (k == "GEMINI_CLI_SYSTEM_SETTINGS_PATH").then(|| custom_str.clone());
        let found = detect_with(Os::Linux, None, &lookup);
        let gemini = by_app(&found, "gemini");
        assert_eq!(gemini.len(), 1);
        assert_eq!(gemini[0].path, custom_str);
    }

    #[test]
    fn missing_files_report_nothing_and_bad_files_report_error() {
        let (_dir, found) = fixture(Os::Linux, &[]);
        assert!(found.is_empty());
        let (_dir, found) = fixture(
            Os::Linux,
            &[(
                &["etc", "claude-code", "managed-settings.json"],
                "{not json",
            )],
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].error.is_some());
        assert!(found[0].keys.is_empty());
    }

    fn provider(id: &str, settings: Value) -> Provider {
        Provider::with_id(id.to_string(), id.to_string(), settings, None)
    }

    #[test]
    fn switch_warns_only_for_overridden_keys() {
        let (_dir, found) = fixture(
            Os::Linux,
            &[
                (
                    &["etc", "claude-code", "managed-settings.json"],
                    CLAUDE_MANAGED,
                ),
                (&["etc", "codex", "managed_config.toml"], CODEX_MANAGED),
            ],
        );
        let claude = provider(
            "relay",
            json!({"env":{"ANTHROPIC_BASE_URL":"https://relay","ANTHROPIC_AUTH_TOKEN":"sk-x"}}),
        );
        let warnings = switch_warnings_with(&AppType::Claude, &claude, &found);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with(SWITCH_WARNING_PREFIX));
        assert!(warnings[0].ends_with("|env.ANTHROPIC_BASE_URL"));
        assert!(!warnings[0].contains("sk-x"), "values are never reported");

        let unrelated = provider("plain", json!({"env":{"ANTHROPIC_AUTH_TOKEN":"sk-x"}}));
        assert!(switch_warnings_with(&AppType::Claude, &unrelated, &found).is_empty());

        let codex = provider(
            "c",
            json!({"auth":{},"config":"model_provider = \"relay\"\n[model_providers.relay]\nbase_url = \"https://r\"\n"}),
        );
        let warnings = switch_warnings_with(&AppType::Codex, &codex, &found);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].ends_with("|model_provider"));
    }

    #[test]
    fn parent_keys_override_children() {
        let sources = vec![ManagedSource {
            app: "claude".into(),
            path: "/etc/claude-code/managed-settings.json".into(),
            format: Format::Json,
            keys: vec!["permissions".into()],
            error: None,
        }];
        let p = provider("p", json!({"permissions":{"allow":["Read"]}}));
        let overview = overrides_for_providers(&AppType::Claude, [&p], sources);
        assert_eq!(
            overview.provider_overrides.get("p").unwrap(),
            &vec!["permissions".to_string()]
        );
    }
}
