//! Comment-preserving editing of JSON/JSONC configuration files.
//!
//! Several CLIs (Gemini CLI, OpenCode) read their JSON config through a JSONC
//! parser, so users may keep `//` and `/* */` comments in them. Rewriting such a
//! file with `serde_json` would drop every comment, and a strict parser would
//! reject it outright. [`JsoncDocument`] edits the file through a concrete
//! syntax tree and rewrites only the top-level entries whose value actually
//! changed, leaving everything else (comments, key order, formatting) intact.

use std::fs;
use std::path::{Path, PathBuf};

use jsonc_parser::cst::{CstInputValue, CstRootNode};
use jsonc_parser::ParseOptions;
use serde_json::{Map, Value};

use crate::config::atomic_write_private;
use crate::error::AppError;

/// A JSON/JSONC file loaded for in-place editing of its top-level object.
pub(crate) struct JsoncDocument {
    path: PathBuf,
    original_source: Option<String>,
    source: String,
    root: Map<String, Value>,
}

impl JsoncDocument {
    /// Load `path`. A missing or blank file is treated as `{}`.
    ///
    /// Returns a localized error (never an empty document) when the existing
    /// content cannot be parsed as JSONC or its root is not an object, so that
    /// callers fail before touching the file.
    pub(crate) fn load(path: &Path) -> Result<Self, AppError> {
        let original_source = if path.exists() {
            Some(fs::read_to_string(path).map_err(|e| AppError::io(path, e))?)
        } else {
            None
        };
        Self::from_source(path, original_source, "{}")
    }

    /// Build a document for `path` from text the caller already read
    /// (`None` when the file does not exist). A missing or blank file starts
    /// from `default_source`, which must be a JSON/JSONC/JSON5 object.
    pub(crate) fn from_source(
        path: &Path,
        original_source: Option<String>,
        default_source: &str,
    ) -> Result<Self, AppError> {
        let source = match original_source.as_deref() {
            Some(text) if !text.trim().is_empty() => text.to_string(),
            _ => default_source.to_string(),
        };

        let cst = parse_cst(path, &source)?;
        let Some(Value::Object(root)) = cst.to_serde_value() else {
            return Err(root_not_object_error(path));
        };

        Ok(Self {
            path: path.to_path_buf(),
            original_source,
            source,
            root,
        })
    }

    /// The parsed top-level object.
    pub(crate) fn root(&self) -> &Map<String, Value> {
        &self.root
    }

    /// The document text including all edits so far.
    pub(crate) fn source(&self) -> &str {
        &self.source
    }

    /// Set a single top-level entry, leaving every other entry's text untouched.
    pub(crate) fn set_root_entry(&mut self, key: &str, value: &Value) -> Result<(), AppError> {
        let mut root = self.root.clone();
        root.insert(key.to_string(), value.clone());
        self.replace_root(&root)
    }

    /// Make the document's top-level object equal to `new_root`.
    ///
    /// Entries whose value is unchanged keep their original text and comments;
    /// changed entries are replaced in place, new ones are appended and missing
    /// ones are removed.
    pub(crate) fn replace_root(&mut self, new_root: &Map<String, Value>) -> Result<(), AppError> {
        let cst = parse_cst(&self.path, &self.source)?;
        let Some(object) = cst.object_value() else {
            return Err(root_not_object_error(&self.path));
        };

        for key in self.root.keys() {
            if !new_root.contains_key(key) {
                if let Some(prop) = object.get(key) {
                    prop.remove();
                }
            }
        }

        for (key, value) in new_root {
            if self.root.get(key) == Some(value) {
                continue;
            }
            match object.get(key) {
                Some(prop) => prop.set_value(to_cst_input(value)),
                None => {
                    object.append(key, to_cst_input(value));
                }
            }
        }

        self.source = cst.to_string();
        self.root = new_root.clone();
        Ok(())
    }

    /// Write the document atomically if its text changed. Returns whether a write happened.
    ///
    /// Every JSONC config edited through this type (Gemini settings/MCP,
    /// OpenCode, OpenClaw) can hold API keys or MCP tokens, so the file is
    /// written owner-only: new files are 0600 and existing files are tightened
    /// to min(current, 0600) on Unix.
    pub(crate) fn save(&self) -> Result<bool, AppError> {
        if self.original_source.as_deref() == Some(self.source.as_str()) {
            return Ok(false);
        }
        if self.original_source.is_none() && self.root.is_empty() {
            // Nothing to write and no file to update: don't create an empty one.
            return Ok(false);
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }
        atomic_write_private(&self.path, self.source.as_bytes())?;
        Ok(true)
    }
}

fn parse_cst(path: &Path, source: &str) -> Result<CstRootNode, AppError> {
    CstRootNode::parse(source, &ParseOptions::default()).map_err(|e| parse_error(path, e))
}

fn to_cst_input(value: &Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(b) => CstInputValue::Bool(*b),
        Value::Number(n) => CstInputValue::Number(n.to_string()),
        Value::String(s) => CstInputValue::String(s.clone()),
        Value::Array(items) => CstInputValue::Array(items.iter().map(to_cst_input).collect()),
        Value::Object(map) => CstInputValue::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), to_cst_input(v)))
                .collect(),
        ),
    }
}

fn parse_error(path: &Path, err: impl std::fmt::Display) -> AppError {
    AppError::localized(
        "jsonc.parse_failed",
        format!(
            "无法解析配置文件 {}（JSON/JSONC）：{err}。文件未被修改，请先修复该文件。",
            path.display()
        ),
        format!(
            "Failed to parse {} as JSON/JSONC: {err}. The file was left unchanged; please fix it first.",
            path.display()
        ),
    )
}

fn root_not_object_error(path: &Path) -> AppError {
    AppError::localized(
        "jsonc.root_not_object",
        format!("配置文件 {} 的顶层必须是 JSON 对象", path.display()),
        format!("The top level of {} must be a JSON object", path.display()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc_from(source: &str) -> (tempfile::TempDir, PathBuf, JsoncDocument) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        fs::write(&path, source).expect("write fixture");
        let doc = JsoncDocument::load(&path).expect("load");
        (dir, path, doc)
    }

    fn with(doc: &JsoncDocument, edit: impl FnOnce(&mut Map<String, Value>)) -> Map<String, Value> {
        let mut root = doc.root().clone();
        edit(&mut root);
        root
    }

    const FIXTURE: &str = r#"{
  // UI preferences
  "ui": { "theme": "GitHub" },
  /* servers managed by hand */
  "mcpServers": {
    "local": { "command": "node" }
  },
  "model": "gemini-2.5-pro"
}
"#;

    #[test]
    fn unchanged_root_is_byte_identical() {
        let (_dir, path, mut doc) = doc_from(FIXTURE);
        let root = doc.root().clone();
        doc.replace_root(&root).unwrap();
        assert!(!doc.save().unwrap());
        assert_eq!(fs::read_to_string(path).unwrap(), FIXTURE);
    }

    #[test]
    fn replacing_one_section_keeps_comments_and_key_order() {
        let (_dir, path, mut doc) = doc_from(FIXTURE);
        let root = with(&doc, |root| {
            root["mcpServers"] =
                json!({ "local": { "command": "node" }, "new": { "command": "uvx" } });
        });
        doc.replace_root(&root).unwrap();
        assert!(doc.save().unwrap());

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("// UI preferences"), "{text}");
        assert!(text.contains("/* servers managed by hand */"), "{text}");
        let ui = text.find("\"ui\"").unwrap();
        let mcp = text.find("\"mcpServers\"").unwrap();
        let model = text.find("\"model\"").unwrap();
        assert!(ui < mcp && mcp < model, "{text}");
        let reparsed: Value = json5::from_str(&text).unwrap();
        assert_eq!(Value::Object(root), reparsed);
    }

    #[test]
    fn adding_and_removing_keys_produces_valid_jsonc() {
        let (_dir, path, mut doc) = doc_from(FIXTURE);
        let root = with(&doc, |root| {
            root.remove("model");
            root.insert(
                "security".into(),
                json!({ "auth": { "selectedType": "gemini-api-key" } }),
            );
        });
        doc.replace_root(&root).unwrap();
        doc.save().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("gemini-2.5-pro"));
        assert!(text.contains("// UI preferences"));
        let reparsed: Value = json5::from_str(&text).unwrap();
        assert_eq!(Value::Object(root.clone()), reparsed);
        // Strict-JSON keys (Gemini CLI parses with JSON.parse after stripping comments).
        assert!(text.contains("\"security\""), "{text}");

        // Remove first and middle entries as well.
        let mut doc = JsoncDocument::load(&path).unwrap();
        let root = with(&doc, |root| {
            root.remove("ui");
            root.remove("mcpServers");
        });
        doc.replace_root(&root).unwrap();
        doc.save().unwrap();
        let reparsed: Value = json5::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(Value::Object(root), reparsed);
    }

    #[test]
    fn missing_or_blank_file_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        let mut doc = JsoncDocument::load(&path).unwrap();
        assert!(doc.root().is_empty());
        let mut root = Map::new();
        root.insert("a".into(), json!({ "b": [] }));
        doc.replace_root(&root).unwrap();
        doc.save().unwrap();
        let reparsed: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(reparsed, json!({ "a": { "b": [] } }));

        fs::write(&path, "  \n").unwrap();
        assert!(JsoncDocument::load(&path).unwrap().root().is_empty());
    }

    #[test]
    fn unparsable_or_non_object_content_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{ \"a\": ").unwrap();
        assert!(matches!(
            JsoncDocument::load(&path),
            Err(AppError::Localized {
                key: "jsonc.parse_failed",
                ..
            })
        ));
        fs::write(&path, "[1, 2]").unwrap();
        assert!(matches!(
            JsoncDocument::load(&path),
            Err(AppError::Localized {
                key: "jsonc.root_not_object",
                ..
            })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn save_writes_owner_only_files() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;

        // New file
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.json");
        let mut doc = JsoncDocument::load(&path).unwrap();
        doc.set_root_entry("apiKey", &json!("sk-secret")).unwrap();
        assert!(doc.save().unwrap());
        assert_eq!(mode(&path), 0o600);

        // Existing 0644 file is tightened
        let (_dir, path, mut doc) = doc_from(FIXTURE);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        doc.set_root_entry("model", &json!("other")).unwrap();
        assert!(doc.save().unwrap());
        assert_eq!(mode(&path), 0o600);
    }
}
