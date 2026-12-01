//! Pin a provider per project without switching the global config (AG-01,
//! ADR-0017).
//!
//! `.cc-switch.toml` gains a `[provider]` table (`claude = "Kimi"`), which
//! holds names only and is safe to commit. Pinning writes project-scoped
//! config, never the user-level live files:
//!
//! | App | Direct mode | Proxy mode (takeover on) |
//! |---|---|---|
//! | Claude Code | `env` keys in `<project>/.claude/settings.local.json` | routing rules on the project directory (RT-05) |
//! | Gemini CLI | `<project>/.gemini/.env` + `security.auth.selectedType` in `<project>/.gemini/settings.json` | same |
//! | Codex | the provider exposed as `codex --profile cc-<slug>` (AG-04) | same |
//!
//! Secrets only go into files the CLIs treat as local (`settings.local.json`,
//! `.gemini/.env`); a warning is returned when such a file is tracked by
//! git or not ignored. Every key CC Switch writes is recorded with the value
//! it replaced in `<config dir>/project-pins.json`, so unpinning restores
//! exactly the previous state; a key the user changed since is left alone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::routing::{self, RoutingConditions, RoutingRule};
use crate::services::profile_link::PROJECT_FILE;
use crate::store::AppState;

const PINS_FILE: &str = "project-pins.json";

/// Claude Code env keys that select the provider. Keys the pinned provider
/// does not set are written empty so the user-level value does not leak in.
const CLAUDE_PROVIDER_KEYS: &[&str] = &[
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
];

/// How a pin reaches the CLI.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PinMode {
    /// Project-scoped config files.
    File,
    /// Routing rules on the project directory (proxy takeover is on).
    Route,
    /// A Codex profile (`codex --profile cc-<slug>`).
    Profile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum FileKind {
    /// `env` object of a Claude Code settings file.
    ClaudeEnv,
    /// `KEY=value` lines of a `.env` file.
    DotEnv,
    /// Dotted JSON paths of a Gemini CLI settings file.
    JsonPath,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeyChange {
    previous: Option<String>,
    written: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileChange {
    path: String,
    kind: FileKind,
    /// The file did not exist before the pin.
    created: bool,
    keys: BTreeMap<String, KeyChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PinRecord {
    project: String,
    app: String,
    provider_id: String,
    provider_name: String,
    mode: PinMode,
    #[serde(default)]
    files: Vec<FileChange>,
    #[serde(default)]
    rule_ids: Vec<String>,
    /// The Codex profile was exposed by this pin (not before).
    #[serde(default)]
    exposed_profile: bool,
    /// `.cc-switch.toml` was created by this pin.
    #[serde(default)]
    created_project_file: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PinsState {
    #[serde(default)]
    pins: Vec<PinRecord>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinOutcome {
    pub mode: PinMode,
    /// Files written (absolute paths).
    pub files: Vec<String>,
    /// e.g. a secret file that git tracks.
    pub warnings: Vec<String>,
    /// How to use the pin when it needs a command (Codex profile).
    #[cfg_attr(test, ts(optional))]
    pub hint: Option<String>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPin {
    pub app: String,
    /// Provider name from `.cc-switch.toml`.
    pub provider: String,
    /// Applied by CC Switch on this device (recorded), and how.
    #[cfg_attr(test, ts(optional))]
    pub mode: Option<PinMode>,
    pub files: Vec<String>,
}

fn pins_path() -> PathBuf {
    crate::config::get_app_config_dir().join(PINS_FILE)
}

fn load_state() -> PinsState {
    std::fs::read(pins_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_state(s: &PinsState) -> Result<(), AppError> {
    let bytes = serde_json::to_vec_pretty(s).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write(&pins_path(), &bytes)
}

fn supported(app: &AppType) -> Result<(), AppError> {
    if matches!(app, AppType::Claude | AppType::Codex | AppType::Gemini) {
        Ok(())
    } else {
        Err(AppError::localized(
            "project_pin.unsupported_app",
            format!("{} 不支持按项目固定供应商", app.as_str()),
            format!("{} providers cannot be pinned per project", app.as_str()),
        ))
    }
}

fn project_root(dir: &str) -> Result<PathBuf, AppError> {
    let p = PathBuf::from(dir.trim());
    if !p.is_dir() {
        return Err(AppError::localized(
            "project_pin.project_missing",
            format!("项目目录不存在：{}", p.display()),
            format!("Project folder not found: {}", p.display()),
        ));
    }
    Ok(p.canonicalize().unwrap_or(p))
}

fn read_text(path: &Path) -> Option<String> {
    crate::config::read_to_string_overlaid(path).ok()
}

// ---- .cc-switch.toml -------------------------------------------------------

/// `[provider]` of the nearest `.cc-switch.toml` at or above `dir`, with the
/// directory it was found in.
pub fn find_pins(dir: &Path) -> Option<(PathBuf, BTreeMap<String, String>)> {
    for d in dir.ancestors() {
        let path = d.join(PROJECT_FILE);
        let Some(text) = read_text(&path) else {
            continue;
        };
        let doc: toml::Table = match toml::from_str(&text) {
            Ok(t) => t,
            Err(e) => {
                log::warn!("ignoring invalid {}: {e}", path.display());
                return None;
            }
        };
        let pins = doc
            .get("provider")
            .and_then(|v| v.as_table())
            .map(|t| {
                t.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        return Some((d.to_path_buf(), pins));
    }
    None
}

/// Set or remove `[provider].<app>`; returns whether the file was created.
/// A file left empty by a removal that this pin created is deleted.
fn edit_project_file(
    root: &Path,
    app: &str,
    name: Option<&str>,
    delete_if_empty: bool,
) -> Result<bool, AppError> {
    let path = root.join(PROJECT_FILE);
    let existing = read_text(&path);
    let created = existing.is_none();
    let mut doc: toml_edit::DocumentMut = existing
        .unwrap_or_default()
        .parse()
        .map_err(|e| AppError::Config(format!("{}: {e}", path.display())))?;
    match name {
        Some(name) => {
            if !doc.contains_table("provider") {
                doc["provider"] = toml_edit::table();
            }
            doc["provider"][app] = toml_edit::value(name);
        }
        None => {
            if let Some(t) = doc.get_mut("provider").and_then(|i| i.as_table_mut()) {
                t.remove(app);
                if t.is_empty() {
                    doc.remove("provider");
                }
            }
        }
    }
    let text = doc.to_string();
    if name.is_none() && delete_if_empty && text.trim().is_empty() {
        crate::config::delete_file(&path)?;
    } else {
        crate::config::atomic_write(&path, text.as_bytes())?;
    }
    Ok(created)
}

// ---- project-scoped files --------------------------------------------------

fn json_object(text: Option<&str>, path: &Path) -> Result<Map<String, Value>, AppError> {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(Map::new()),
        Some(t) => match serde_json::from_str::<Value>(t) {
            Ok(Value::Object(m)) => Ok(m),
            _ => Err(AppError::Config(format!(
                "{} is not a JSON object; nothing was changed",
                path.display()
            ))),
        },
    }
}

fn write_json(path: &Path, map: Map<String, Value>) -> Result<(), AppError> {
    let mut text = serde_json::to_string_pretty(&Value::Object(map))
        .map_err(|e| AppError::JsonSerialize { source: e })?;
    text.push('\n');
    crate::config::atomic_write(path, text.as_bytes())
}

fn json_get<'a>(map: &'a Map<String, Value>, dotted: &str) -> Option<&'a Value> {
    let mut parts = dotted.split('.');
    let mut cur = map.get(parts.next()?)?;
    for p in parts {
        cur = cur.get(p)?;
    }
    Some(cur)
}

fn json_set(map: &mut Map<String, Value>, dotted: &str, value: Option<Value>) {
    let parts: Vec<&str> = dotted.split('.').collect();
    let (last, parents) = parts.split_last().expect("non-empty path");
    let mut cur = map;
    for p in parents {
        let entry = cur
            .entry(p.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        cur = entry.as_object_mut().expect("object");
    }
    match value {
        Some(v) => {
            cur.insert(last.to_string(), v);
        }
        None => {
            cur.remove(*last);
        }
    }
}

/// Remove empty objects along `dotted` (after a key was removed).
fn json_prune(map: &mut Map<String, Value>, dotted: &str) {
    let parts: Vec<&str> = dotted.split('.').collect();
    for depth in (1..parts.len()).rev() {
        let parent = parts[..depth].join(".");
        if json_get(map, &parent).is_some_and(|v| v.as_object().is_some_and(Map::is_empty)) {
            json_set(map, &parent, None);
        }
    }
}

fn dotenv_parse(text: &str) -> Vec<(Option<String>, String)> {
    text.lines()
        .map(|line| {
            let t = line.trim_start();
            let t = t.strip_prefix("export ").unwrap_or(t);
            let key = t
                .split_once('=')
                .map(|(k, _)| k.trim().to_string())
                .filter(|k| !k.is_empty() && !k.starts_with('#'));
            (key, line.to_string())
        })
        .collect()
}

fn dotenv_value(line: &str) -> String {
    let v = line.split_once('=').map(|(_, v)| v.trim()).unwrap_or("");
    v.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .map(|s| s.replace("\\\"", "\"").replace("\\\\", "\\"))
        .unwrap_or_else(|| v.to_string())
}

fn dotenv_line(key: &str, value: &str) -> String {
    format!(
        "{key}=\"{}\"",
        value.replace('\\', "\\\\").replace('"', "\\\"")
    )
}

/// Current value of `key` in a file of `kind`.
fn current(
    kind: FileKind,
    text: Option<&str>,
    key: &str,
    path: &Path,
) -> Result<Option<String>, AppError> {
    Ok(match kind {
        FileKind::ClaudeEnv => json_object(text, path)?
            .get("env")
            .and_then(|e| e.get(key))
            .and_then(Value::as_str)
            .map(str::to_string),
        FileKind::JsonPath => json_get(&json_object(text, path)?, key)
            .and_then(Value::as_str)
            .map(str::to_string),
        FileKind::DotEnv => text.and_then(|t| {
            dotenv_parse(t)
                .into_iter()
                .rev()
                .find(|(k, _)| k.as_deref() == Some(key))
                .map(|(_, l)| dotenv_value(&l))
        }),
    })
}

/// Apply `values` (key → new value or `None` to remove) to the file.
fn write_keys(
    kind: FileKind,
    path: &Path,
    values: &BTreeMap<String, Option<String>>,
) -> Result<(), AppError> {
    let text = read_text(path);
    match kind {
        FileKind::ClaudeEnv | FileKind::JsonPath => {
            let mut map = json_object(text.as_deref(), path)?;
            for (key, value) in values {
                let dotted = if kind == FileKind::ClaudeEnv {
                    format!("env.{key}")
                } else {
                    key.clone()
                };
                json_set(&mut map, &dotted, value.clone().map(Value::String));
                if value.is_none() {
                    json_prune(&mut map, &dotted);
                }
            }
            write_json(path, map)
        }
        FileKind::DotEnv => {
            let mut lines = dotenv_parse(text.as_deref().unwrap_or_default());
            for (key, value) in values {
                let pos = lines.iter().rposition(|(k, _)| k.as_deref() == Some(key));
                match (value, pos) {
                    (Some(v), Some(i)) => lines[i].1 = dotenv_line(key, v),
                    (Some(v), None) => lines.push((Some(key.clone()), dotenv_line(key, v))),
                    (None, Some(i)) => {
                        lines.remove(i);
                    }
                    (None, None) => {}
                }
            }
            let mut out = lines
                .into_iter()
                .map(|(_, l)| l)
                .collect::<Vec<_>>()
                .join("\n");
            if !out.is_empty() {
                out.push('\n');
            }
            crate::config::atomic_write(path, out.as_bytes())
        }
    }
}

fn is_empty_file(kind: FileKind, path: &Path) -> bool {
    let text = read_text(path).unwrap_or_default();
    match kind {
        FileKind::DotEnv => text.trim().is_empty(),
        _ => json_object(Some(&text), path).is_ok_and(|m| m.is_empty()),
    }
}

/// Write `wanted` into the file, recording what each key replaced.
fn apply_file(
    kind: FileKind,
    path: &Path,
    wanted: &BTreeMap<String, String>,
) -> Result<FileChange, AppError> {
    let text = read_text(path);
    let created = text.is_none();
    let mut keys = BTreeMap::new();
    for (key, value) in wanted {
        keys.insert(
            key.clone(),
            KeyChange {
                previous: current(kind, text.as_deref(), key, path)?,
                written: value.clone(),
            },
        );
    }
    let values = wanted
        .iter()
        .map(|(k, v)| (k.clone(), Some(v.clone())))
        .collect();
    write_keys(kind, path, &values)?;
    Ok(FileChange {
        path: path.display().to_string(),
        kind,
        created,
        keys,
    })
}

/// Undo a recorded change: keys still holding what CC Switch wrote get
/// their previous value back (or are removed); a created file left empty is
/// deleted.
fn revert_file(change: &FileChange) -> Result<(), AppError> {
    let path = Path::new(&change.path);
    let text = read_text(path);
    if text.is_none() {
        return Ok(());
    }
    let mut values = BTreeMap::new();
    for (key, k) in &change.keys {
        if current(change.kind, text.as_deref(), key, path)?.as_deref() == Some(k.written.as_str())
        {
            values.insert(key.clone(), k.previous.clone());
        }
    }
    if !values.is_empty() {
        write_keys(change.kind, path, &values)?;
    }
    if change.created && is_empty_file(change.kind, path) {
        crate::config::delete_file(path)?;
    }
    Ok(())
}

/// Warn when a file holding secrets is tracked by git or not ignored.
fn git_warning(root: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(root).ok()?;
    let git = |args: &[&str]| {
        let mut cmd = std::process::Command::new("git");
        cmd.arg("-C").arg(root).args(args).arg(rel);
        crate::process_util::hide_console_window(&mut cmd);
        cmd.output().ok()
    };
    let inside = git(&["ls-files", "--error-unmatch"])?;
    if inside.status.success() {
        return Some(format!(
            "{} is tracked by git and now holds an API key; remove it from the repository",
            rel.display()
        ));
    }
    let ignored = git(&["check-ignore", "-q"])?;
    // 0 = ignored, 1 = not ignored, 128 = not a repository / no git.
    if ignored.status.code() == Some(1) {
        return Some(format!(
            "{} is not ignored by git and holds an API key; add it to .gitignore",
            rel.display()
        ));
    }
    None
}

fn env_of(provider: &Provider) -> BTreeMap<String, String> {
    provider
        .settings_config
        .get("env")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn claude_files(root: &Path, provider: &Provider) -> Result<Vec<FileChange>, AppError> {
    let mut env = env_of(provider);
    for key in CLAUDE_PROVIDER_KEYS {
        env.entry(key.to_string()).or_default();
    }
    let path = root.join(".claude").join("settings.local.json");
    Ok(vec![apply_file(FileKind::ClaudeEnv, &path, &env)?])
}

fn gemini_files(root: &Path, provider: &Provider) -> Result<Vec<FileChange>, AppError> {
    let env = env_of(provider);
    let has_key = env
        .iter()
        .any(|(k, v)| matches!(k.as_str(), "GEMINI_API_KEY" | "GOOGLE_API_KEY") && !v.is_empty());
    let mut out = vec![apply_file(
        FileKind::DotEnv,
        &root.join(".gemini").join(".env"),
        &env,
    )?];
    if has_key {
        let auth = BTreeMap::from([(
            "security.auth.selectedType".to_string(),
            "gemini-api-key".to_string(),
        )]);
        out.push(apply_file(
            FileKind::JsonPath,
            &root.join(".gemini").join("settings.json"),
            &auth,
        )?);
    }
    Ok(out)
}

fn route_rules(
    state: &AppState,
    app: &AppType,
    root: &Path,
    provider: &Provider,
) -> Result<Vec<String>, AppError> {
    let dir = root.display().to_string();
    let name = format!(
        "Project pin: {}",
        root.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| dir.clone())
    );
    let sep = if dir.contains('\\') { '\\' } else { '/' };
    let ids = vec![
        uuid::Uuid::new_v4().to_string(),
        uuid::Uuid::new_v4().to_string(),
    ];
    let new_rules = [dir.clone(), format!("{dir}{sep}*")]
        .into_iter()
        .zip(&ids)
        .map(|(pattern, id)| RoutingRule {
            id: id.clone(),
            name: name.clone(),
            enabled: true,
            conditions: RoutingConditions {
                project: Some(pattern),
                ..Default::default()
            },
            target_provider_id: provider.id.clone(),
            model_rewrite: None,
        });
    let mut rules: Vec<RoutingRule> = new_rules.collect();
    rules.extend(routing::list_rules(&state.db, app.as_str())?);
    routing::save_rules(&state.db, app.as_str(), &rules)?;
    Ok(ids)
}

fn remove_rules(state: &AppState, app: &str, ids: &[String]) -> Result<(), AppError> {
    if ids.is_empty() {
        return Ok(());
    }
    let rules: Vec<RoutingRule> = routing::list_rules(&state.db, app)?
        .into_iter()
        .filter(|r| !ids.contains(&r.id))
        .collect();
    routing::save_rules(&state.db, app, &rules)?;
    Ok(())
}

fn undo(state: &AppState, record: &PinRecord) -> Result<(), AppError> {
    for change in record.files.iter().rev() {
        revert_file(change)?;
    }
    remove_rules(state, &record.app, &record.rule_ids)?;
    if record.exposed_profile {
        crate::services::codex_profiles::set_exposed(state, &record.provider_id, false)?;
    }
    Ok(())
}

/// Pin `provider` (id or name) for `app` in `project_dir`.
pub fn pin(
    state: &AppState,
    project_dir: &str,
    app: &AppType,
    provider: &str,
) -> Result<PinOutcome, AppError> {
    supported(app)?;
    let root = project_root(project_dir)?;
    let provider = crate::services::launch::resolve_provider(state, app, provider)?;
    let project = root.display().to_string();

    // Re-pinning replaces the previous pin of this project and app.
    let mut pins = load_state();
    if let Some(i) = pins
        .pins
        .iter()
        .position(|p| p.project == project && p.app == app.as_str())
    {
        let old = pins.pins.remove(i);
        undo(state, &old)?;
    }

    let proxied = futures::executor::block_on(state.db.get_proxy_config_for_app(app.as_str()))
        .map(|c| c.enabled)
        .unwrap_or(false);
    let mut record = PinRecord {
        project: project.clone(),
        app: app.as_str().to_string(),
        provider_id: provider.id.clone(),
        provider_name: provider.name.clone(),
        mode: PinMode::File,
        files: Vec::new(),
        rule_ids: Vec::new(),
        exposed_profile: false,
        created_project_file: false,
    };
    let mut warnings = Vec::new();
    let mut hint = None;
    let result: Result<(), AppError> = (|| {
        if proxied {
            record.mode = PinMode::Route;
            record.rule_ids = route_rules(state, app, &root, &provider)?;
        } else {
            match app {
                AppType::Claude => record.files = claude_files(&root, &provider)?,
                AppType::Gemini => record.files = gemini_files(&root, &provider)?,
                _ => {
                    record.mode = PinMode::Profile;
                    let already = crate::services::codex_profiles::list(state)?
                        .into_iter()
                        .find(|e| e.provider_id == provider.id);
                    if !already.as_ref().is_some_and(|e| e.exposed) {
                        crate::services::codex_profiles::set_exposed(state, &provider.id, true)?;
                        record.exposed_profile = true;
                    }
                    let entry = crate::services::codex_profiles::list(state)?
                        .into_iter()
                        .find(|e| e.provider_id == provider.id);
                    if let Some(e) = entry {
                        hint = Some(format!(
                            "codex --profile {} (key in {}), or cc-switch-cli run --app codex",
                            e.profile_name,
                            e.env_key.unwrap_or_default()
                        ));
                    }
                }
            }
        }
        for change in &record.files {
            let path = Path::new(&change.path);
            let secret = change.kind != FileKind::JsonPath;
            if secret {
                if let Some(w) = git_warning(&root, path) {
                    warnings.push(w);
                }
            }
        }
        record.created_project_file =
            edit_project_file(&root, app.as_str(), Some(&provider.name), false)?;
        Ok(())
    })();
    if let Err(e) = result {
        // Leave nothing half-applied.
        let _ = undo(state, &record);
        return Err(e);
    }
    let outcome = PinOutcome {
        mode: record.mode,
        files: record.files.iter().map(|f| f.path.clone()).collect(),
        warnings,
        hint,
    };
    pins.pins.push(record);
    save_state(&pins)?;
    Ok(outcome)
}

/// Remove the pin of `app` in `project_dir`: exactly what the pin added.
pub fn unpin(state: &AppState, project_dir: &str, app: &AppType) -> Result<(), AppError> {
    supported(app)?;
    let root = project_root(project_dir)?;
    let project = root.display().to_string();
    let mut pins = load_state();
    let record = pins
        .pins
        .iter()
        .position(|p| p.project == project && p.app == app.as_str())
        .map(|i| pins.pins.remove(i));
    let created_file = record.as_ref().is_some_and(|r| r.created_project_file);
    if let Some(record) = &record {
        undo(state, record)?;
    }
    if root.join(PROJECT_FILE).exists() {
        edit_project_file(&root, app.as_str(), None, created_file)?;
    }
    save_state(&pins)
}

/// Pins named in the project's `.cc-switch.toml`, with what this device
/// applied for them.
pub fn list(project_dir: &str) -> Result<Vec<ProjectPin>, AppError> {
    let root = project_root(project_dir)?;
    let project = root.display().to_string();
    let names = find_pins(&root)
        .filter(|(dir, _)| dir == &root)
        .map(|(_, p)| p)
        .unwrap_or_default();
    let state = load_state();
    Ok(names
        .into_iter()
        .map(|(app, provider)| {
            let record = state
                .pins
                .iter()
                .find(|p| p.project == project && p.app == app);
            ProjectPin {
                mode: record.map(|r| r.mode),
                files: record
                    .map(|r| r.files.iter().map(|f| f.path.clone()).collect())
                    .unwrap_or_default(),
                app,
                provider,
            }
        })
        .collect())
}

/// The provider pinned for `app` in the project containing `cwd` (used by
/// `cc-switch-cli run` when no `--provider` is given).
pub fn pinned_provider(cwd: &Path, app: &AppType) -> Option<String> {
    find_pins(cwd).and_then(|(_, pins)| pins.get(app.as_str()).cloned())
}

#[cfg(test)]
#[path = "project_pin_tests.rs"]
mod tests;
