//! The fixed engine that executes declarative app specs (PL-05 / PL-06).
//!
//! It only ever touches the files a spec declares, resolved under the home
//! directory and re-checked at write time (no symlink may lead outside the
//! home directory, the file itself must not be a symlink). All writes go
//! through `config::apply_staged` / `atomic_write`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::formats::Document;
use super::spec::{check_declared_path, AppSpec, FileFormat, McpFormat};
use crate::error::AppError;

/// Resolve a declared file to an absolute path and make sure the path
/// cannot escape the home directory through symlinks.
pub fn resolve_file(spec: &AppSpec, file_id: &str) -> Result<PathBuf, AppError> {
    let file = spec
        .file(file_id)
        .ok_or_else(|| AppError::InvalidInput(format!("undeclared file '{file_id}'")))?;
    resolve_home_path(file.path_for_os())
}

/// Resolve any declared `~/` path (prompt file, skills folder) with the same
/// checks as declared files.
pub fn resolve_home_path(raw: &str) -> Result<PathBuf, AppError> {
    let rel = check_declared_path(raw)?;
    let home = crate::config::get_home_dir();
    let full = home.join(rel);
    ensure_inside(&home, &full)?;
    Ok(full)
}

pub(crate) fn ensure_inside(home: &Path, full: &Path) -> Result<(), AppError> {
    let escape = || {
        AppError::InvalidInput(format!(
            "{} resolves outside the home directory",
            full.display()
        ))
    };
    if std::fs::symlink_metadata(full).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(escape());
    }
    // The deepest existing ancestor decides where the file really lands.
    let mut existing = full.parent();
    while let Some(dir) = existing {
        if dir.exists() {
            break;
        }
        existing = dir.parent();
    }
    let canon_home = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
    match existing.map(|d| d.canonicalize()) {
        Some(Ok(real)) if real.starts_with(&canon_home) => Ok(()),
        _ => Err(escape()),
    }
}

// ---------------------------------------------------------------------------
// JSON / env documents
// ---------------------------------------------------------------------------

fn read_text(path: &Path) -> Result<Option<String>, AppError> {
    if !crate::config::overlay_exists(path) {
        return Ok(None);
    }
    crate::config::read_to_string_overlaid(path)
        .map(Some)
        .map_err(|e| AppError::io(path, e))
}

pub fn read_json(path: &Path) -> Result<Map<String, Value>, AppError> {
    match read_text(path)? {
        None => Ok(Map::new()),
        Some(t) if t.trim().is_empty() => Ok(Map::new()),
        Some(t) => match serde_json::from_str::<Value>(&t) {
            Ok(Value::Object(m)) => Ok(m),
            Ok(_) => Err(AppError::Config(format!(
                "{} is not a JSON object",
                path.display()
            ))),
            Err(source) => Err(AppError::Json {
                path: path.display().to_string(),
                source,
            }),
        },
    }
}

fn env_quote(value: &str) -> String {
    let plain = !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:@+,=".contains(c));
    if plain {
        value.to_string()
    } else {
        format!(
            "\"{}\"",
            value
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
        )
    }
}

/// Set or remove variables in a `.env` text, keeping other lines.
pub fn update_env(text: &str, changes: &BTreeMap<String, Option<String>>) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut done = std::collections::HashSet::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        let key = body.split('=').next().unwrap_or("").trim();
        if !trimmed.starts_with('#') && body.contains('=') {
            if let Some(change) = changes.get(key) {
                if done.insert(key.to_string()) {
                    if let Some(v) = change {
                        out.push(format!("{key}={}", env_quote(v)));
                    }
                }
                continue;
            }
        }
        out.push(line.to_string());
    }
    for (key, change) in changes {
        if let (false, Some(v)) = (done.contains(key), change) {
            out.push(format!("{key}={}", env_quote(v)));
        }
    }
    let mut text = out.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// Read a variable from `.env` text (quotes removed).
#[cfg(test)]
pub fn read_env(text: &str, key: &str) -> Option<String> {
    text.lines().rev().find_map(|line| {
        let body = line.trim_start();
        let body = body.strip_prefix("export ").unwrap_or(body);
        let (k, v) = body.split_once('=')?;
        if k.trim() != key || line.trim_start().starts_with('#') {
            return None;
        }
        let v = v.trim();
        let unquoted = v
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .map(|s| {
                s.replace("\\n", "\n")
                    .replace("\\\"", "\"")
                    .replace("\\\\", "\\")
            })
            .unwrap_or_else(|| v.to_string());
        Some(unquoted)
    })
}

// ---------------------------------------------------------------------------
// Provider switch
// ---------------------------------------------------------------------------

/// Substitute `{{field}}` in the string leaves of `value`. `None` when a
/// referenced field is empty (the key is then removed).
pub fn render(value: &Value, fields: &BTreeMap<String, String>) -> Option<Value> {
    match value {
        Value::String(s) => {
            let mut out = String::new();
            let mut rest = s.as_str();
            while let Some(start) = rest.find("{{") {
                out.push_str(&rest[..start]);
                let after = &rest[start + 2..];
                let end = after.find("}}")?;
                let v = fields
                    .get(after[..end].trim())
                    .map(|v| v.trim())
                    .filter(|v| !v.is_empty())?;
                out.push_str(v);
                rest = &after[end + 2..];
            }
            out.push_str(rest);
            Some(Value::String(out))
        }
        Value::Array(items) => items
            .iter()
            .map(|i| render(i, fields))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| render(v, fields).map(|v| (k.clone(), v)))
            .collect::<Option<Map<_, _>>>()
            .map(Value::Object),
        other => Some(other.clone()),
    }
}

/// Write a provider's values into the app's files (all files or none).
pub fn apply_provider(
    spec: &AppSpec,
    values: &BTreeMap<String, String>,
) -> Result<Vec<PathBuf>, AppError> {
    let mut by_file: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for w in &spec.provider.writes {
        by_file.entry(w.file.as_str()).or_default().push(w);
    }
    let mut targets = Vec::new();
    for file_id in by_file.keys() {
        targets.push((*file_id, resolve_file(spec, file_id)?));
    }
    crate::config::apply_staged(
        || {
            for (file_id, path) in &targets {
                let format = spec.file(file_id).expect("validated").format;
                let writes = &by_file[file_id];
                match format {
                    FileFormat::Json | FileFormat::Toml | FileFormat::Yaml => {
                        // EX-07: TOML / YAML keep comments and unknown keys.
                        let mut doc = Document::load(path, format)?;
                        for w in writes {
                            let segs: Vec<&str> = w.path.split('.').collect();
                            doc.set(&segs, render(&w.value, values))?;
                        }
                        doc.save(path)?;
                    }
                    FileFormat::Env => {
                        let text = read_text(path)?.unwrap_or_default();
                        let changes = writes
                            .iter()
                            .map(|w| {
                                let v = render(&w.value, values)
                                    .and_then(|v| v.as_str().map(str::to_string));
                                (w.path.clone(), v)
                            })
                            .collect();
                        crate::config::write_text_file(path, &update_env(&text, &changes))?;
                    }
                }
            }
            Ok(())
        },
        |_| {},
    )?;
    Ok(targets.into_iter().map(|(_, p)| p).collect())
}

// ---------------------------------------------------------------------------
// MCP
// ---------------------------------------------------------------------------

fn kind_of(spec: &Value) -> &str {
    spec.get("type")
        .and_then(Value::as_str)
        .unwrap_or(if spec.get("command").is_some() {
            "stdio"
        } else {
            "http"
        })
}

fn copy(from: &Value, to: &mut Map<String, Value>, keys: &[&str]) {
    for key in keys {
        if let Some(v) = from.get(*key) {
            to.insert((*key).to_string(), v.clone());
        }
    }
}

/// CC Switch's server spec → the app's entry.
pub fn mcp_to_app(format: McpFormat, spec: &Value) -> Value {
    let mut out = Map::new();
    let kind = kind_of(spec);
    if format == McpFormat::Goose {
        return goose_entry(spec, kind);
    }
    match (format, kind) {
        (_, "stdio") => {
            if format == McpFormat::Typed {
                out.insert("type".into(), "stdio".into());
            }
            copy(spec, &mut out, &["command", "args", "env", "cwd"]);
        }
        (McpFormat::Gemini, "http") => {
            out.insert(
                "httpUrl".into(),
                spec.get("url").cloned().unwrap_or_default(),
            );
            copy(spec, &mut out, &["headers"]);
        }
        (McpFormat::Gemini, _) => copy(spec, &mut out, &["url", "headers"]),
        (_, kind) => {
            out.insert("type".into(), kind.into());
            copy(spec, &mut out, &["url", "headers"]);
        }
    }
    Value::Object(out)
}

/// Goose extension entry (EX-08). `name` is added by [`update_mcp_servers`].
fn goose_entry(spec: &Value, kind: &str) -> Value {
    let mut out = Map::new();
    if kind == "stdio" {
        out.insert("type".into(), "stdio".into());
        if let Some(c) = spec.get("command") {
            out.insert("cmd".into(), c.clone());
        }
        out.insert(
            "args".into(),
            spec.get("args")
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        );
        if let Some(env) = spec.get("env") {
            out.insert("envs".into(), env.clone());
        }
    } else {
        let t = if kind == "sse" {
            "sse"
        } else {
            "streamable_http"
        };
        out.insert("type".into(), t.into());
        copy(spec, &mut out, &["url"]);
        if let Some(u) = out.remove("url") {
            out.insert("uri".into(), u);
        }
        copy(spec, &mut out, &["headers"]);
    }
    out.insert("enabled".into(), true.into());
    out.insert("timeout".into(), 300.into());
    Value::Object(out)
}

fn goose_from_app(obj: &Map<String, Value>) -> Option<Value> {
    let mut out = Map::new();
    match obj.get("type").and_then(Value::as_str)? {
        "stdio" => {
            out.insert("type".into(), "stdio".into());
            out.insert("command".into(), obj.get("cmd")?.as_str()?.into());
            if let Some(a) = obj
                .get("args")
                .filter(|a| a.as_array().is_some_and(|a| !a.is_empty()))
            {
                out.insert("args".into(), a.clone());
            }
            if let Some(e) = obj
                .get("envs")
                .filter(|e| e.as_object().is_some_and(|e| !e.is_empty()))
            {
                out.insert("env".into(), e.clone());
            }
        }
        t @ ("streamable_http" | "sse") => {
            out.insert(
                "type".into(),
                if t == "sse" { "sse" } else { "http" }.into(),
            );
            out.insert("url".into(), obj.get("uri")?.as_str()?.into());
            if let Some(h) = obj
                .get("headers")
                .filter(|h| h.as_object().is_some_and(|h| !h.is_empty()))
            {
                out.insert("headers".into(), h.clone());
            }
        }
        // `builtin` / `platform` / `frontend` extensions are Goose's own.
        _ => return None,
    }
    Some(Value::Object(out))
}

/// The app's entry → CC Switch's server spec (`None` if unrecognised).
pub fn mcp_from_app(format: McpFormat, entry: &Value) -> Option<Value> {
    let obj = entry.as_object()?;
    if format == McpFormat::Goose {
        return goose_from_app(obj);
    }
    let mut out = Map::new();
    if obj.get("command").and_then(Value::as_str).is_some() {
        out.insert("type".into(), "stdio".into());
        copy(entry, &mut out, &["command", "args", "env", "cwd"]);
        return Some(Value::Object(out));
    }
    let (kind, url) = match (format, obj.get("httpUrl"), obj.get("url")) {
        (McpFormat::Gemini, Some(u), _) => ("http", u.clone()),
        (McpFormat::Gemini, None, Some(u)) => ("sse", u.clone()),
        (_, _, Some(u)) => (
            match obj.get("type").and_then(Value::as_str) {
                Some("sse") => "sse",
                _ => "http",
            },
            u.clone(),
        ),
        _ => return None,
    };
    out.insert("type".into(), kind.into());
    out.insert("url".into(), url);
    copy(entry, &mut out, &["headers"]);
    Some(Value::Object(out))
}

struct McpLocation {
    path: PathBuf,
    file_format: FileFormat,
    key: String,
    format: McpFormat,
}

fn mcp_location(spec: &AppSpec) -> Result<McpLocation, AppError> {
    let mcp = spec
        .mcp
        .as_ref()
        .ok_or_else(|| AppError::InvalidInput(format!("{} has no MCP support", spec.name)))?;
    let file_format = spec
        .file(&mcp.file)
        .map(|f| f.format)
        .unwrap_or(FileFormat::Json);
    Ok(McpLocation {
        path: resolve_file(spec, &mcp.file)?,
        file_format,
        key: mcp.path.clone(),
        format: mcp.format,
    })
}

/// MCP servers in the app's file, as CC Switch specs.
pub fn read_mcp_servers(spec: &AppSpec) -> Result<BTreeMap<String, Value>, AppError> {
    let loc = mcp_location(spec)?;
    let doc = Document::load(&loc.path, loc.file_format)?;
    let segs: Vec<&str> = loc.key.split('.').collect();
    Ok(doc
        .get(&segs)
        .as_ref()
        .and_then(Value::as_object)
        .map(|servers| {
            servers
                .iter()
                .filter_map(|(id, e)| mcp_from_app(loc.format, e).map(|s| (id.clone(), s)))
                .collect()
        })
        .unwrap_or_default())
}

/// Add/replace (`Some`) or remove (`None`) MCP servers in the app's file.
/// Only the changed servers' entries are rewritten (EX-07: comments and
/// other entries of TOML / YAML files stay untouched).
pub fn update_mcp_servers(
    spec: &AppSpec,
    changes: &BTreeMap<String, Option<Value>>,
) -> Result<(), AppError> {
    let loc = mcp_location(spec)?;
    let mut doc = Document::load(&loc.path, loc.file_format)?;
    let base: Vec<&str> = loc.key.split('.').collect();
    if doc.get(&base).is_none() && changes.values().any(Option::is_some) {
        doc.set(&base, Some(Value::Object(Map::new())))?;
    }
    for (id, change) in changes {
        let mut segs = base.clone();
        segs.push(id);
        let entry = change.as_ref().map(|server| {
            let mut entry = mcp_to_app(loc.format, server);
            if loc.format == McpFormat::Goose {
                if let Some(obj) = entry.as_object_mut() {
                    obj.insert("name".into(), id.as_str().into());
                }
            }
            entry
        });
        if entry.is_none() && doc.get(&segs).is_none() {
            continue;
        }
        doc.set(&segs, entry)?;
    }
    doc.save(&loc.path)
}
