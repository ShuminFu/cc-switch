//! Declarative plugins (PL-05).
//!
//! A plugin is one JSON document (`<data>/plugins/<name>.json` or
//! `<data>/plugins/<name>/plugin.json`) in the `cc-switch-plugin` format. It
//! can add a declarative app ([`AppSpec`]) and provider presets for the
//! built-in apps. Plugins are data only — there is no code to run — and are
//! inactive until the user enables them (Settings → Advanced → Extensions,
//! which shows the files a plugin may write).
//!
//! CA-19: plugins listed in the signed catalog are downloaded with a
//! minisign signature (`<url>.sig`, the release key) that is verified before
//! anything reaches the plugins folder; the signature is kept next to the
//! plugin (`plugin.json.sig`) and re-checked on every scan. Plugins without a
//! signature file are local plugins and are listed as unsigned.
//!
//! CA-20: a plugin may add usage-script templates (`usageScripts`): data and
//! script text that run in the usage-script QuickJS sandbox like any
//! hand-written script.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::spec::{valid_id, AppSpec};
use crate::database::Database;
use crate::error::AppError;

pub const PLUGIN_FORMAT: &str = "cc-switch-plugin";
pub const SCHEMA_VERSION: u32 = 1;
const ENABLED_KEY: &str = "plugins_enabled";
const MAX_PLUGINS: usize = 64;
const MAX_PLUGIN_BYTES: u64 = 256 * 1024;
const MAX_PRESETS_PER_APP: usize = 50;
const MAX_USAGE_SCRIPTS: usize = 20;
const MAX_USAGE_SCRIPT_BYTES: usize = 64 * 1024;
/// Signature file kept next to a catalog-installed plugin.
pub const SIGNATURE_SUFFIX: &str = ".sig";

/// A usage-script template (CA-20). `code` is a usage script in the format
/// of the usage-script editor and runs in its QuickJS sandbox.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UsageScriptTemplate {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub description: Option<String>,
    pub code: String,
    /// Seconds (2-30); the editor's default when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub timeout: Option<u32>,
}

/// A template of an enabled plugin, as the template picker lists it.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUsageTemplate {
    pub plugin_id: String,
    pub plugin_name: String,
    #[serde(flatten)]
    pub template: UsageScriptTemplate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginManifest {
    pub format: String,
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<AppSpec>,
    /// Built-in app id → preset objects (same shape as the bundled presets).
    #[serde(default)]
    pub presets: BTreeMap<String, Vec<Value>>,
    /// CA-20: usage-script templates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usage_scripts: Vec<UsageScriptTemplate>,
}

/// One plugin as the UI lists it.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    /// Plugin id (file name when the document could not be read).
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub file: String,
    pub enabled: bool,
    /// Why the plugin is not loaded (invalid documents are never enabled).
    pub error: Option<String>,
    /// Id of the app it adds.
    pub app_id: Option<String>,
    /// Home-relative files the plugin may write.
    pub declared_paths: Vec<String>,
    /// Built-in apps it adds presets for.
    pub preset_apps: Vec<String>,
    /// CA-19: installed from the catalog with a valid signature.
    pub signed: bool,
    /// CA-20: names of the usage-script templates it adds.
    pub usage_scripts: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LoadedPlugin {
    pub file: PathBuf,
    pub manifest: Option<PluginManifest>,
    pub error: Option<String>,
    /// A signature file next to the plugin verified (CA-19).
    pub signed: bool,
}

pub fn plugins_dir() -> PathBuf {
    crate::config::cc_switch_data_dir().join("plugins")
}

fn validate_usage_scripts(list: &[UsageScriptTemplate]) -> Result<(), AppError> {
    if list.len() > MAX_USAGE_SCRIPTS {
        return Err(AppError::InvalidInput(format!(
            "plugin: more than {MAX_USAGE_SCRIPTS} usage scripts"
        )));
    }
    let mut ids = HashSet::new();
    for t in list {
        if !valid_id(&t.id) || !ids.insert(t.id.as_str()) {
            return Err(AppError::InvalidInput(format!(
                "plugin: usage script id '{}' is not valid or repeated",
                t.id
            )));
        }
        if t.name.trim().is_empty() || t.name.len() > 80 {
            return Err(AppError::InvalidInput(
                "plugin: usage script name must be 1-80 characters".into(),
            ));
        }
        if t.code.trim().is_empty() || t.code.len() > MAX_USAGE_SCRIPT_BYTES {
            return Err(AppError::InvalidInput(format!(
                "plugin: usage script '{}' must have 1 byte to 64 KB of code",
                t.id
            )));
        }
        if t.timeout.is_some_and(|s| !(2..=30).contains(&s)) {
            return Err(AppError::InvalidInput(format!(
                "plugin: usage script '{}' timeout must be 2-30 seconds",
                t.id
            )));
        }
    }
    Ok(())
}

fn validate_preset(app: &str, preset: &Value) -> Result<(), AppError> {
    let name_ok = preset
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|n| !n.trim().is_empty() && n.len() <= 80);
    if !name_ok || !preset.get("settingsConfig").is_some_and(Value::is_object) {
        return Err(AppError::InvalidInput(format!(
            "{app} preset needs a name and a settingsConfig object"
        )));
    }
    Ok(())
}

/// Parse and validate one plugin document. `reserved` are app ids a plugin
/// app must not take (built-in apps and declarative apps).
pub fn parse_manifest(data: &[u8], reserved: &HashSet<String>) -> Result<PluginManifest, AppError> {
    let m: PluginManifest =
        serde_json::from_slice(data).map_err(|e| AppError::InvalidInput(format!("plugin: {e}")))?;
    if m.format != PLUGIN_FORMAT {
        return Err(AppError::InvalidInput(format!(
            "plugin: format must be '{PLUGIN_FORMAT}'"
        )));
    }
    if m.schema_version != SCHEMA_VERSION {
        return Err(AppError::InvalidInput(format!(
            "plugin: unsupported schemaVersion {}",
            m.schema_version
        )));
    }
    if !valid_id(&m.id) || m.name.trim().is_empty() || m.version.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "plugin: id (lowercase letters, digits, '-'), name and version are required".into(),
        ));
    }
    if m.app.is_none() && m.presets.is_empty() && m.usage_scripts.is_empty() {
        return Err(AppError::InvalidInput(
            "plugin: adds no app, presets or usage scripts".into(),
        ));
    }
    validate_usage_scripts(&m.usage_scripts)?;
    if let Some(app) = &m.app {
        app.validate()?;
        if reserved.contains(&app.id) {
            return Err(AppError::InvalidInput(format!(
                "plugin: app id '{}' is already taken",
                app.id
            )));
        }
    }
    for (app, presets) in &m.presets {
        if crate::app_adapter::resolve_app_id(app).is_none() {
            return Err(AppError::InvalidInput(format!(
                "plugin: presets for unknown app '{app}'"
            )));
        }
        if presets.len() > MAX_PRESETS_PER_APP {
            return Err(AppError::InvalidInput(format!(
                "plugin: more than {MAX_PRESETS_PER_APP} presets for {app}"
            )));
        }
        for p in presets {
            validate_preset(app, p)?;
        }
    }
    Ok(m)
}

fn candidate_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            let meta = std::fs::symlink_metadata(&path).ok()?;
            if meta.is_file() && path.extension().is_some_and(|x| x == "json") {
                Some(path)
            } else if meta.is_dir() {
                let inner = path.join("plugin.json");
                std::fs::symlink_metadata(&inner)
                    .is_ok_and(|m| m.is_file())
                    .then_some(inner)
            } else {
                None // symlinks are ignored
            }
        })
        .collect();
    files.sort();
    files.truncate(MAX_PLUGINS);
    files
}

/// The signature file of a plugin document.
pub fn signature_path(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(SIGNATURE_SUFFIX);
    PathBuf::from(name)
}

fn signature_error(e: AppError) -> AppError {
    AppError::localized(
        "plugin.signature_invalid",
        format!("插件签名校验失败: {e}"),
        format!("Plugin signature verification failed: {e}"),
    )
}

/// Verify `data` against its signature file, if there is one. `Ok(true)`:
/// signed; `Ok(false)`: no signature (a local plugin).
fn check_signature(file: &Path, data: &[u8], pubkey: &str) -> Result<bool, AppError> {
    let sig_path = signature_path(file);
    if std::fs::symlink_metadata(&sig_path).is_err() {
        return Ok(false);
    }
    let sig = std::fs::read_to_string(&sig_path).map_err(|e| AppError::io(&sig_path, e))?;
    crate::services::catalog::verify(data, &sig, pubkey).map_err(signature_error)?;
    Ok(true)
}

/// Read every plugin in `dir`. Later duplicates of an id are rejected.
pub fn scan(dir: &Path, builtin_ids: &HashSet<String>) -> Vec<LoadedPlugin> {
    scan_with_key(dir, builtin_ids, crate::services::catalog::RELEASE_PUBKEY)
}

/// [`scan`] with the key signatures are checked against (tests).
pub fn scan_with_key(dir: &Path, builtin_ids: &HashSet<String>, pubkey: &str) -> Vec<LoadedPlugin> {
    let mut seen_ids = HashSet::new();
    let mut reserved = builtin_ids.clone();
    let mut out = Vec::new();
    for file in candidate_files(dir) {
        let mut signed = false;
        let result = std::fs::metadata(&file)
            .map_err(|e| AppError::io(&file, e))
            .and_then(|m| {
                if m.len() > MAX_PLUGIN_BYTES {
                    Err(AppError::InvalidInput("plugin: file is too large".into()))
                } else {
                    std::fs::read(&file).map_err(|e| AppError::io(&file, e))
                }
            })
            .and_then(|data| {
                signed = check_signature(&file, &data, pubkey)?;
                parse_manifest(&data, &reserved)
            })
            .and_then(|m| {
                if seen_ids.insert(m.id.clone()) {
                    Ok(m)
                } else {
                    Err(AppError::InvalidInput(format!(
                        "plugin: id '{}' is used by another plugin",
                        m.id
                    )))
                }
            });
        match result {
            Ok(m) => {
                if let Some(app) = &m.app {
                    reserved.insert(app.id.clone());
                }
                out.push(LoadedPlugin {
                    file,
                    manifest: Some(m),
                    error: None,
                    signed,
                });
            }
            Err(e) => out.push(LoadedPlugin {
                file,
                manifest: None,
                error: Some(e.to_string()),
                signed: false,
            }),
        }
    }
    out
}

pub fn enabled_ids(db: &Database) -> HashSet<String> {
    db.get_setting(ENABLED_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .collect()
}

pub fn set_enabled(db: &Database, id: &str, enabled: bool) -> Result<(), AppError> {
    let mut ids = enabled_ids(db);
    if enabled {
        ids.insert(id.to_string());
    } else {
        ids.remove(id);
    }
    let mut list: Vec<String> = ids.into_iter().collect();
    list.sort();
    let text = serde_json::to_string(&list).map_err(|source| AppError::JsonSerialize { source })?;
    db.set_setting(ENABLED_KEY, &text)
}

pub fn info(plugin: &LoadedPlugin, enabled: &HashSet<String>) -> PluginInfo {
    let file = plugin.file.display().to_string();
    match &plugin.manifest {
        Some(m) => PluginInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            version: m.version.clone(),
            description: m.description.clone(),
            file,
            enabled: enabled.contains(&m.id),
            error: None,
            app_id: m.app.as_ref().map(|a| a.id.clone()),
            declared_paths: m
                .app
                .iter()
                .flat_map(|a| a.files.iter().map(|f| f.path_for_os().to_string()))
                .collect(),
            preset_apps: m.presets.keys().cloned().collect(),
            signed: plugin.signed,
            usage_scripts: m.usage_scripts.iter().map(|t| t.name.clone()).collect(),
        },
        None => {
            let stem = plugin
                .file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            PluginInfo {
                id: stem.clone(),
                name: stem,
                version: String::new(),
                description: None,
                file,
                enabled: false,
                error: plugin.error.clone(),
                app_id: None,
                declared_paths: Vec::new(),
                preset_apps: Vec::new(),
                signed: false,
                usage_scripts: Vec::new(),
            }
        }
    }
}

/// Enabled, valid plugins.
pub fn active<'a>(
    plugins: &'a [LoadedPlugin],
    enabled: &'a HashSet<String>,
) -> impl Iterator<Item = &'a PluginManifest> {
    plugins
        .iter()
        .filter_map(|p| p.manifest.as_ref())
        .filter(|m| enabled.contains(&m.id))
}

/// Append the presets of active plugins to catalog presets (by app id).
pub fn merge_presets(
    presets: &mut serde_json::Map<String, Value>,
    plugins: &[LoadedPlugin],
    enabled: &HashSet<String>,
) {
    for m in active(plugins, enabled) {
        for (app, list) in &m.presets {
            let canonical = crate::app_adapter::resolve_app_id(app)
                .map(|a| a.as_str().to_string())
                .unwrap_or_else(|| app.clone());
            let entry = presets
                .entry(canonical)
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Value::Array(items) = entry {
                items.extend(list.iter().cloned());
            }
        }
    }
}

/// CA-20: usage-script templates of the active plugins.
pub fn usage_templates(
    plugins: &[LoadedPlugin],
    enabled: &HashSet<String>,
) -> Vec<PluginUsageTemplate> {
    active(plugins, enabled)
        .flat_map(|m| {
            m.usage_scripts.iter().map(|t| PluginUsageTemplate {
                plugin_id: m.id.clone(),
                plugin_name: m.name.clone(),
                template: t.clone(),
            })
        })
        .collect()
}
