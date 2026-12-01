//! Project-scoped MCP servers (EX-02).
//!
//! A server from the MCP list can be enabled for one repository instead of
//! user-wide: CC Switch writes it into the project's `.mcp.json`
//! (`mcpServers`, read by Claude Code) and/or `.gemini/settings.json`
//! (`mcpServers`, read by Gemini CLI). Those files are usually committed, so
//! secrets are never written inline: secret-looking `env` / `headers` values
//! (SR-01 key rule, keychain references, known token shapes) become `${VAR}`
//! references that both CLIs expand from the environment, and the UI lists
//! the variables to set.
//!
//! Only entries CC Switch wrote are ever replaced or removed; which ids those
//! are is kept per project in the `settings` table (`mcp_project_managed`).
//! Servers the user added to the file by hand are left alone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::database::Database;
use crate::error::AppError;
use crate::services::declarative_apps::engine::mcp_to_app;
use crate::services::declarative_apps::spec::McpFormat;

const MANAGED_KEY: &str = "mcp_project_managed";

/// Which CLI's project file.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectMcpApp {
    /// `<project>/.mcp.json`
    Claude,
    /// `<project>/.gemini/settings.json`
    Gemini,
}

impl ProjectMcpApp {
    fn key(self) -> &'static str {
        match self {
            ProjectMcpApp::Claude => "claude",
            ProjectMcpApp::Gemini => "gemini",
        }
    }

    fn file(self, project: &Path) -> PathBuf {
        match self {
            ProjectMcpApp::Claude => project.join(".mcp.json"),
            ProjectMcpApp::Gemini => project.join(".gemini").join("settings.json"),
        }
    }

    fn format(self) -> McpFormat {
        match self {
            ProjectMcpApp::Claude => McpFormat::Standard,
            ProjectMcpApp::Gemini => McpFormat::Gemini,
        }
    }
}

/// One server in a project file.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMcpEntry {
    pub id: String,
    /// Written by CC Switch (otherwise added by hand and never touched).
    pub managed: bool,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMcpState {
    pub project_dir: String,
    pub claude: Vec<ProjectMcpEntry>,
    pub gemini: Vec<ProjectMcpEntry>,
    /// Environment variables the written servers reference (`${VAR}`).
    pub required_env: Vec<String>,
}

type Managed = BTreeMap<String, BTreeMap<String, BTreeSet<String>>>;

fn load_managed(db: &Database) -> Managed {
    db.get_setting(MANAGED_KEY)
        .ok()
        .flatten()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_managed(db: &Database, managed: &Managed) -> Result<(), AppError> {
    let text =
        serde_json::to_string(managed).map_err(|source| AppError::JsonSerialize { source })?;
    db.set_setting(MANAGED_KEY, &text)
}

/// The project directory, absolute and existing.
fn project_root(dir: &str) -> Result<PathBuf, AppError> {
    let path = PathBuf::from(dir.trim());
    if dir.trim().is_empty() || !path.is_absolute() || !path.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "'{dir}' is not an existing project folder"
        )));
    }
    Ok(path.canonicalize().unwrap_or(path))
}

fn read_doc(path: &Path) -> Result<Map<String, Value>, AppError> {
    if !crate::config::overlay_exists(path) {
        return Ok(Map::new());
    }
    let text = crate::config::read_to_string_overlaid(path).map_err(|e| AppError::io(path, e))?;
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(&text).map_err(|e| AppError::json(path, e))? {
        Value::Object(m) => Ok(m),
        _ => Err(AppError::Config(format!(
            "{} is not a JSON object",
            path.display()
        ))),
    }
}

// ---------------------------------------------------------------------------
// Secrets → `${VAR}` references
// ---------------------------------------------------------------------------

/// Token shapes that are secrets whatever key holds them.
fn looks_like_secret(s: &str) -> bool {
    static PATTERNS: std::sync::OnceLock<Vec<regex::Regex>> = std::sync::OnceLock::new();
    PATTERNS
        .get_or_init(|| {
            [
                r"sk-[A-Za-z0-9_\-]{12,}",
                r"gh[pousr]_[A-Za-z0-9]{20,}",
                r"github_pat_[A-Za-z0-9_]{20,}",
                r"AIza[0-9A-Za-z_\-]{20,}",
                r"xox[abposr]-[A-Za-z0-9\-]{10,}",
                r"eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}",
                r"ccs-secret:v1:",
            ]
            .iter()
            .map(|p| regex::Regex::new(p).expect("valid pattern"))
            .collect()
        })
        .iter()
        .any(|re| re.is_match(s))
}

fn is_var_ref(s: &str) -> bool {
    let t = s.trim();
    t.starts_with("${") && t.ends_with('}') && !t[2..t.len() - 1].contains(['$', '{', '}'])
}

/// `server_id` + `name` → `SERVER_ID_NAME` (an environment variable name).
fn var_name(parts: &[&str]) -> String {
    let joined = parts.join("_");
    let mut out: String = joined
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

/// Replace secrets in `spec` (a CC Switch server spec) by `${VAR}`
/// references; returns the variables used.
pub fn externalize_secrets(server_id: &str, spec: &mut Value) -> Vec<String> {
    let mut vars: Vec<String> = Vec::new();
    let mut secrets: Vec<(String, String)> = Vec::new(); // (value, var)
    let Some(obj) = spec.as_object_mut() else {
        return vars;
    };
    for section in ["env", "headers"] {
        let Some(map) = obj.get_mut(section).and_then(Value::as_object_mut) else {
            continue;
        };
        for (k, v) in map.iter_mut() {
            let Some(s) = v.as_str() else { continue };
            if s.is_empty() || is_var_ref(s) {
                continue;
            }
            if !(crate::secrets::is_secret_key(k) || looks_like_secret(s)) {
                continue;
            }
            let var = if section == "env" {
                var_name(&[k])
            } else {
                var_name(&[server_id, k])
            };
            let bearer =
                section == "headers" && s.len() > 7 && s[..7].eq_ignore_ascii_case("bearer ");
            let secret = if bearer { &s[7..] } else { s };
            secrets.push((secret.to_string(), var.clone()));
            *v = Value::String(if bearer {
                format!("Bearer ${{{var}}}")
            } else {
                format!("${{{var}}}")
            });
            vars.push(var);
        }
    }
    // Secrets repeated in args / url / command, and token shapes anywhere.
    fn scrub(
        v: &mut Value,
        server_id: &str,
        secrets: &[(String, String)],
        vars: &mut Vec<String>,
        n: &mut usize,
    ) {
        match v {
            Value::String(s) => {
                for (secret, var) in secrets {
                    if secret.len() >= 8 && s.contains(secret.as_str()) {
                        *s = s.replace(secret.as_str(), &format!("${{{var}}}"));
                    }
                }
                if looks_like_secret(s) {
                    *n += 1;
                    let var = var_name(&[server_id, "SECRET", &n.to_string()]);
                    // Keep a `--flag=` prefix, replace the value.
                    *s = match s.split_once('=') {
                        Some((flag, value))
                            if looks_like_secret(value) && !looks_like_secret(flag) =>
                        {
                            format!("{flag}=${{{var}}}")
                        }
                        _ => format!("${{{var}}}"),
                    };
                    vars.push(var);
                }
            }
            Value::Array(items) => items
                .iter_mut()
                .for_each(|i| scrub(i, server_id, secrets, vars, n)),
            Value::Object(map) => map
                .values_mut()
                .for_each(|i| scrub(i, server_id, secrets, vars, n)),
            _ => {}
        }
    }
    let mut n = 0;
    for key in ["command", "args", "url", "cwd"] {
        if let Some(v) = obj.get_mut(key) {
            scrub(v, server_id, &secrets, &mut vars, &mut n);
        }
    }
    vars.sort();
    vars.dedup();
    vars
}

/// Variables referenced by an entry (`${VAR}` anywhere in its strings).
fn referenced_vars(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::String(s) => {
            let mut rest = s.as_str();
            while let Some(start) = rest.find("${") {
                let after = &rest[start + 2..];
                let Some(end) = after.find('}') else { break };
                let name = &after[..end];
                if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    out.insert(name.to_string());
                }
                rest = &after[end + 1..];
            }
        }
        Value::Array(items) => items.iter().for_each(|i| referenced_vars(i, out)),
        Value::Object(map) => map.values().for_each(|i| referenced_vars(i, out)),
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Entry points
// ---------------------------------------------------------------------------

/// What the project's files hold, and which entries CC Switch manages.
pub fn status(db: &Database, project_dir: &str) -> Result<ProjectMcpState, AppError> {
    let root = project_root(project_dir)?;
    let key = root.to_string_lossy().to_string();
    let managed = load_managed(db);
    let mut state = ProjectMcpState {
        project_dir: key.clone(),
        claude: Vec::new(),
        gemini: Vec::new(),
        required_env: Vec::new(),
    };
    let mut vars = BTreeSet::new();
    for app in [ProjectMcpApp::Claude, ProjectMcpApp::Gemini] {
        let ours = managed
            .get(&key)
            .and_then(|m| m.get(app.key()))
            .cloned()
            .unwrap_or_default();
        let doc = read_doc(&app.file(&root))?;
        let entries: Vec<ProjectMcpEntry> = doc
            .get("mcpServers")
            .and_then(Value::as_object)
            .map(|servers| {
                servers
                    .iter()
                    .map(|(id, entry)| {
                        let is_ours = ours.contains(id);
                        if is_ours {
                            referenced_vars(entry, &mut vars);
                        }
                        ProjectMcpEntry {
                            id: id.clone(),
                            managed: is_ours,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        match app {
            ProjectMcpApp::Claude => state.claude = entries,
            ProjectMcpApp::Gemini => state.gemini = entries,
        }
    }
    state.required_env = vars.into_iter().collect();
    Ok(state)
}

/// Make exactly `server_ids` (from the MCP list) CC Switch's servers in the
/// project file of `app`: new ones are written, deselected ones removed.
/// Entries added by hand are kept; an id the user already uses for a
/// hand-written entry is refused.
pub fn set_servers(
    db: &Database,
    project_dir: &str,
    app: ProjectMcpApp,
    server_ids: &[String],
) -> Result<ProjectMcpState, AppError> {
    let root = project_root(project_dir)?;
    let key = root.to_string_lossy().to_string();
    let all = db.get_all_mcp_servers()?;
    let mut managed = load_managed(db);
    let ours = managed
        .get(&key)
        .and_then(|m| m.get(app.key()))
        .cloned()
        .unwrap_or_default();

    let path = app.file(&root);
    let mut doc = read_doc(&path)?;
    let mut servers = doc
        .get("mcpServers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let before = servers.clone();

    for id in &ours {
        if !server_ids.contains(id) {
            servers.shift_remove(id);
        }
    }
    let mut now_ours = BTreeSet::new();
    for id in server_ids {
        let server = all
            .get(id)
            .ok_or_else(|| AppError::InvalidInput(format!("unknown MCP server '{id}'")))?;
        if servers.contains_key(id) && !ours.contains(id) {
            return Err(AppError::localized(
                "mcp.project_conflict",
                format!("项目文件中已有手动添加的同名服务器 '{id}'，未做修改。"),
                format!("The project file already has a server '{id}' added by hand; nothing was changed."),
            ));
        }
        let mut spec = server.server.clone();
        externalize_secrets(id, &mut spec);
        servers.insert(id.clone(), mcp_to_app(app.format(), &spec));
        now_ours.insert(id.clone());
    }

    if servers != before {
        if servers.is_empty() && doc.len() == 1 && doc.contains_key("mcpServers") {
            doc.insert("mcpServers".into(), Value::Object(Map::new()));
        } else {
            doc.insert("mcpServers".into(), Value::Object(servers));
        }
        let mut text = serde_json::to_string_pretty(&doc)
            .map_err(|source| AppError::JsonSerialize { source })?;
        text.push('\n');
        crate::config::write_text_file(&path, &text)?;
    }

    let entry = managed.entry(key.clone()).or_default();
    if now_ours.is_empty() {
        entry.remove(app.key());
    } else {
        entry.insert(app.key().to_string(), now_ours);
    }
    if entry.is_empty() {
        managed.remove(&key);
    }
    save_managed(db, &managed)?;
    status(db, project_dir)
}

#[cfg(test)]
#[path = "mcp_project_tests.rs"]
mod tests;
