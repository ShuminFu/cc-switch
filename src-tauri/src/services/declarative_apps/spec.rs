//! Declarative app specs (PL-05 / PL-06) and their validation.
//!
//! A spec says which files an app's CLI reads, how a provider's fields
//! (`apiKey`, `baseUrl`, `model`) are written into them and where its MCP
//! servers live. Specs are plain data: they are parsed with
//! `deny_unknown_fields`, validated here, and executed only by the fixed
//! engine in `engine.rs` — no code from a spec ever runs.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;

/// Provider fields a spec can use (fixed so the UI can label them).
pub const FIELDS: [&str; 3] = ["apiKey", "baseUrl", "model"];

/// First path segments under the home directory that a spec may never
/// declare: credentials, shell start-up files and CC Switch's own data.
const DENIED_PREFIXES: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker",
    ".netrc",
    ".git-credentials",
    ".cc-switch",
    ".bashrc",
    ".bash_profile",
    ".profile",
    ".zshrc",
    ".zprofile",
    ".zshenv",
    ".config/fish",
    ".config/gh",
    ".config/gcloud",
    "Library/Keychains",
];

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileFormat {
    /// A JSON object; write paths are dotted keys.
    Json,
    /// `KEY=VALUE` lines; the write path is the variable name.
    Env,
    /// A TOML document (EX-07); dotted keys, edited in place with comments kept.
    Toml,
    /// A YAML mapping (EX-07); dotted keys, only the written keys' lines change.
    Yaml,
}

impl FileFormat {
    /// JSON, TOML and YAML: key-path documents that can also hold MCP servers.
    pub fn is_structured(self) -> bool {
        !matches!(self, FileFormat::Env)
    }
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeclaredFile {
    pub id: String,
    /// Home-relative path, e.g. `~/.qwen/settings.json`.
    pub path: String,
    /// Optional Windows-specific home-relative path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub windows_path: Option<String>,
    pub format: FileFormat,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldSpec {
    /// One of [`FIELDS`].
    pub key: String,
    #[serde(default)]
    pub required: bool,
    /// Placeholder shown in the form (plugin text, not translated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub placeholder: Option<String>,
}

/// One value written when a provider is switched to. String leaves of
/// `value` may contain `{{apiKey}}` / `{{baseUrl}}` / `{{model}}`; when a
/// referenced field is empty the key is removed instead.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WriteSpec {
    pub file: String,
    pub path: String,
    #[cfg_attr(test, ts(type = "unknown"))]
    pub value: Value,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderSpec {
    pub fields: Vec<FieldSpec>,
    pub writes: Vec<WriteSpec>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PresetSpec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub website: Option<String>,
    /// Field values (`baseUrl`, `model`; never `apiKey`).
    #[cfg_attr(test, ts(type = "Record<string, string>"))]
    pub values: std::collections::BTreeMap<String, String>,
}

/// How MCP server specs are shaped in the app's file.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpFormat {
    /// `{command,args,env}` / `{type:"http"|"sse",url,headers}` (Claude Code style).
    Standard,
    /// Gemini CLI style: stdio as standard, `httpUrl` for streamable HTTP, `url` for SSE.
    Gemini,
    /// Crush style: an explicit `type` (`stdio` / `http` / `sse`) on every entry.
    Typed,
    /// Goose `extensions` (EX-08): `{name, type: stdio, cmd, args, envs}` /
    /// `{name, type: streamable_http | sse, uri, headers}`, plus `enabled` and
    /// `timeout`.
    Goose,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpSpec {
    pub file: String,
    /// Dotted path of the servers object, e.g. `mcpServers`.
    pub path: String,
    pub format: McpFormat,
}

/// Proxy takeover of a declarative app (CA-18): the protocol its provider
/// speaks and the provider field that holds the base URL. While taken over,
/// the field is written as `http://127.0.0.1:<port>/x/<app>/<provider>`.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProxySpec {
    pub protocol: crate::proxy::passthrough::Protocol,
    pub base_url_field: String,
}

/// Session files of a declarative app (CA-22): JSON Lines files found by a
/// home-relative glob, one file per session. Field paths are dotted keys
/// (`message.role`; a numeric segment indexes an array).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionsSpec {
    /// A home-relative pattern such as `~/.acme/sessions/*.jsonl`: `*`
    /// matches within one name, a `**` segment any number of folders. The
    /// first folder is literal.
    pub glob: String,
    pub role: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub timestamp: Option<String>,
    /// Session id field; the file name is used when no line has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub session_id: Option<String>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppSpec {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub homepage: Option<String>,
    pub files: Vec<DeclaredFile>,
    pub provider: ProviderSpec,
    #[serde(default)]
    pub presets: Vec<PresetSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub mcp: Option<McpSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub proxy: Option<ProxySpec>,
    /// CA-21: home-relative Markdown file that receives enabled prompts
    /// shared with the app (between CC Switch markers, user text kept).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub prompt_file: Option<String>,
    /// CA-21: home-relative folder that receives the skills selected for the
    /// app (one sub-folder per skill).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub skills_dir: Option<String>,
    /// CA-22: where the app keeps its sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub sessions: Option<SessionsSpec>,
}

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::InvalidInput(msg.into())
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.starts_with('-')
}

/// Check a dotted key path (`a.b.c`).
fn valid_key_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 200
        && path.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '$'))
        })
}

/// Parse and check a home-relative path: `~/` prefix, only normal
/// components, not under a denied prefix. Returns the relative part.
pub fn check_declared_path(raw: &str) -> Result<PathBuf, AppError> {
    let rel = raw
        .strip_prefix("~/")
        .ok_or_else(|| invalid(format!("path '{raw}' must start with ~/")))?;
    if rel.is_empty() || rel.contains('\\') || rel.contains('\0') {
        return Err(invalid(format!("path '{raw}' is not allowed")));
    }
    let rel_path = Path::new(rel);
    if !rel_path
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(invalid(format!(
            "path '{raw}' must not contain '..' or '.'"
        )));
    }
    let normalized = rel.trim_end_matches('/');
    for denied in DENIED_PREFIXES {
        if normalized == *denied || normalized.starts_with(&format!("{denied}/")) {
            return Err(invalid(format!("path '{raw}' is in a protected location")));
        }
    }
    Ok(rel_path.to_path_buf())
}

impl DeclaredFile {
    /// The home-relative path for this OS.
    pub fn path_for_os(&self) -> &str {
        if cfg!(windows) {
            self.windows_path.as_deref().unwrap_or(&self.path)
        } else {
            &self.path
        }
    }
}

impl AppSpec {
    pub fn file(&self, id: &str) -> Option<&DeclaredFile> {
        self.files.iter().find(|f| f.id == id)
    }

    /// Full validation: ids, paths, field names, write targets, MCP target.
    pub fn validate(&self) -> Result<(), AppError> {
        if !valid_id(&self.id) {
            return Err(invalid(format!("app id '{}' is not valid", self.id)));
        }
        if self.name.trim().is_empty() || self.name.len() > 80 {
            return Err(invalid("app name must be 1-80 characters"));
        }
        if self.files.is_empty() || self.files.len() > 8 {
            return Err(invalid("an app declares 1-8 files"));
        }
        let mut file_ids = HashSet::new();
        for f in &self.files {
            if !valid_id(&f.id) || !file_ids.insert(f.id.as_str()) {
                return Err(invalid(format!(
                    "file id '{}' is not valid or repeated",
                    f.id
                )));
            }
            check_declared_path(&f.path)?;
            if let Some(w) = &f.windows_path {
                check_declared_path(w)?;
            }
        }
        let mut keys = HashSet::new();
        for field in &self.provider.fields {
            if !FIELDS.contains(&field.key.as_str()) || !keys.insert(field.key.as_str()) {
                return Err(invalid(format!("field '{}' is not supported", field.key)));
            }
        }
        if self.provider.writes.is_empty() || self.provider.writes.len() > 32 {
            return Err(invalid("a provider declares 1-32 writes"));
        }
        for w in &self.provider.writes {
            let file = self
                .file(&w.file)
                .ok_or_else(|| invalid(format!("write targets undeclared file '{}'", w.file)))?;
            let path_ok = match file.format {
                FileFormat::Env => valid_key_path(&w.path) && !w.path.contains('.'),
                _ => valid_key_path(&w.path),
            };
            if !path_ok {
                return Err(invalid(format!("write path '{}' is not valid", w.path)));
            }
            if file.format == FileFormat::Env && !w.value.is_string() {
                return Err(invalid("values written to an env file must be strings"));
            }
            for name in placeholders(&w.value) {
                if !keys.contains(name.as_str()) {
                    return Err(invalid(format!("write uses undeclared field '{name}'")));
                }
            }
        }
        for p in &self.presets {
            if p.name.trim().is_empty() {
                return Err(invalid("preset name must not be empty"));
            }
            if p.values
                .keys()
                .any(|k| k == "apiKey" || !keys.contains(k.as_str()))
            {
                return Err(invalid(format!(
                    "preset '{}' sets an unknown field",
                    p.name
                )));
            }
        }
        if let Some(proxy) = &self.proxy {
            let field = proxy.base_url_field.as_str();
            let written = self
                .provider
                .writes
                .iter()
                .any(|w| placeholders(&w.value).iter().any(|p| p == field));
            if !keys.contains(field) || !written {
                return Err(invalid(format!(
                    "proxy base URL field '{field}' must be a declared field used by a write"
                )));
            }
        }
        if let Some(path) = &self.prompt_file {
            let rel = check_declared_path(path)?;
            let is_md = rel
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"));
            if !is_md || path.contains('*') {
                return Err(invalid("promptFile must be a Markdown (.md) file"));
            }
            if self.files.iter().any(|f| f.path == *path) {
                return Err(invalid("promptFile must not be one of the config files"));
            }
        }
        if let Some(dir) = &self.skills_dir {
            check_declared_path(dir)?;
            if dir.contains('*') {
                return Err(invalid("skillsDir must not contain wildcards"));
            }
        }
        if let Some(sessions) = &self.sessions {
            sessions.validate()?;
        }
        if let Some(mcp) = &self.mcp {
            let file = self
                .file(&mcp.file)
                .ok_or_else(|| invalid(format!("MCP targets undeclared file '{}'", mcp.file)))?;
            if !file.format.is_structured() || !valid_key_path(&mcp.path) {
                return Err(invalid(
                    "MCP servers must live at a key path of a JSON, TOML or YAML file",
                ));
            }
        }
        Ok(())
    }
}

impl SessionsSpec {
    pub fn validate(&self) -> Result<(), AppError> {
        let rel = check_declared_path(&self.glob)?;
        let first = rel
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .unwrap_or_default();
        if first.contains('*') || rel.components().count() < 2 {
            return Err(invalid(
                "sessions.glob needs a literal first folder and a file pattern",
            ));
        }
        let last_is_file = rel.file_name().is_some_and(|n| n.to_string_lossy() != "**");
        if !last_is_file || self.glob.contains('?') || self.glob.contains('[') {
            return Err(invalid(
                "sessions.glob supports '*' and '**' and must end with a file pattern",
            ));
        }
        let fields = [Some(&self.role), Some(&self.text)]
            .into_iter()
            .chain([self.timestamp.as_ref(), self.session_id.as_ref()]);
        for field in fields.flatten() {
            if !valid_key_path(field) {
                return Err(invalid(format!(
                    "sessions field path '{field}' is not valid"
                )));
            }
        }
        Ok(())
    }
}

/// `{{name}}` placeholders used in the string leaves of `value`.
pub fn placeholders(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => {
                let mut rest = s.as_str();
                while let Some(start) = rest.find("{{") {
                    let after = &rest[start + 2..];
                    match after.find("}}") {
                        Some(end) => {
                            out.push(after[..end].trim().to_string());
                            rest = &after[end + 2..];
                        }
                        None => break,
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            Value::Object(map) => map.values().for_each(|i| walk(i, out)),
            _ => {}
        }
    }
    walk(value, &mut out);
    out
}
