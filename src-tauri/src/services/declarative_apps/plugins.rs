//! Declarative plugins (PL-05).
//!
//! A plugin is one JSON document (`<data>/plugins/<name>.json` or
//! `<data>/plugins/<name>/plugin.json`) in the `cc-switch-plugin` format. It
//! can add a declarative app ([`AppSpec`]) and provider presets for the
//! built-in apps. Plugins are data only — there is no code to run — and are
//! inactive until the user enables them (Settings → Advanced → Extensions,
//! which shows the files a plugin may write).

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
}

#[derive(Debug, Clone)]
pub struct LoadedPlugin {
    pub file: PathBuf,
    pub manifest: Option<PluginManifest>,
    pub error: Option<String>,
}

pub fn plugins_dir() -> PathBuf {
    crate::config::cc_switch_data_dir().join("plugins")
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
    if m.app.is_none() && m.presets.is_empty() {
        return Err(AppError::InvalidInput(
            "plugin: adds neither an app nor presets".into(),
        ));
    }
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

/// Read every plugin in `dir`. Later duplicates of an id are rejected.
pub fn scan(dir: &Path, builtin_ids: &HashSet<String>) -> Vec<LoadedPlugin> {
    let mut seen_ids = HashSet::new();
    let mut reserved = builtin_ids.clone();
    let mut out = Vec::new();
    for file in candidate_files(dir) {
        let result = std::fs::metadata(&file)
            .map_err(|e| AppError::io(&file, e))
            .and_then(|m| {
                if m.len() > MAX_PLUGIN_BYTES {
                    Err(AppError::InvalidInput("plugin: file is too large".into()))
                } else {
                    std::fs::read(&file).map_err(|e| AppError::io(&file, e))
                }
            })
            .and_then(|data| parse_manifest(&data, &reserved))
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
                });
            }
            Err(e) => out.push(LoadedPlugin {
                file,
                manifest: None,
                error: Some(e.to_string()),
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
