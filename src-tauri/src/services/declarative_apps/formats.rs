//! Structured documents of the declarative engine (EX-07): JSON, TOML and
//! YAML files edited by key path.
//!
//! TOML goes through `toml_edit`, so comments, ordering and formatting of
//! everything that is not written stay as they were. YAML has no
//! comment-preserving editor in the dependency tree; [`yaml`] edits the text
//! line by line instead: only the lines of the key being written are
//! replaced, every other line (comments included) is kept byte for byte, and
//! the result is parsed again before it is written.

use std::path::Path;

use serde_json::{Map, Value};

use super::spec::FileFormat;
use crate::error::AppError;

/// A JSON, TOML or YAML file loaded for editing.
pub enum Document {
    Json(Map<String, Value>),
    Toml(toml_edit::DocumentMut),
    Yaml(String),
}

fn read_text(path: &Path) -> Result<Option<String>, AppError> {
    if !crate::config::overlay_exists(path) {
        return Ok(None);
    }
    crate::config::read_to_string_overlaid(path)
        .map(Some)
        .map_err(|e| AppError::io(path, e))
}

impl Document {
    /// Load `path` (a missing or empty file is an empty document). A file
    /// that does not parse is an error and is never overwritten.
    pub fn load(path: &Path, format: FileFormat) -> Result<Self, AppError> {
        let text = read_text(path)?.unwrap_or_default();
        match format {
            FileFormat::Json => super::engine::read_json(path).map(Document::Json),
            FileFormat::Toml => text
                .parse::<toml_edit::DocumentMut>()
                .map(Document::Toml)
                .map_err(|e| AppError::Config(format!("{}: {e}", path.display()))),
            FileFormat::Yaml => {
                yaml::parse(&text)
                    .map_err(|e| AppError::Config(format!("{}: {e}", path.display())))?;
                Ok(Document::Yaml(text))
            }
            FileFormat::Env => Err(AppError::InvalidInput(
                "env files are not structured documents".into(),
            )),
        }
    }

    /// The whole document as JSON.
    pub fn to_json(&self) -> Map<String, Value> {
        match self {
            Document::Json(m) => m.clone(),
            Document::Toml(doc) => match toml_to_json(doc.as_item()) {
                Value::Object(m) => m,
                _ => Map::new(),
            },
            Document::Yaml(text) => match yaml::parse(text) {
                Ok(Value::Object(m)) => m,
                _ => Map::new(),
            },
        }
    }

    /// The value at `segs`.
    pub fn get(&self, segs: &[&str]) -> Option<Value> {
        let doc = self.to_json();
        let (first, rest) = segs.split_first()?;
        let mut cur = doc.get(*first)?;
        for seg in rest {
            cur = cur.as_object()?.get(*seg)?;
        }
        Some(cur.clone())
    }

    /// Set (`Some`) or remove (`None`) the value at `segs`, creating parent
    /// tables / mappings.
    pub fn set(&mut self, segs: &[&str], value: Option<Value>) -> Result<(), AppError> {
        if segs.is_empty() {
            return Err(AppError::InvalidInput("empty key path".into()));
        }
        match self {
            Document::Json(m) => {
                json_set(m, segs, value);
                Ok(())
            }
            Document::Toml(doc) => {
                toml_set(doc.as_table_mut(), segs, value);
                Ok(())
            }
            Document::Yaml(text) => {
                *text = yaml::set(text, segs, value.as_ref())?;
                Ok(())
            }
        }
    }

    /// Serialized text.
    pub fn render(&self) -> Result<String, AppError> {
        match self {
            Document::Json(m) => {
                let mut text = serde_json::to_string_pretty(m)
                    .map_err(|source| AppError::JsonSerialize { source })?;
                text.push('\n');
                Ok(text)
            }
            Document::Toml(doc) => Ok(doc.to_string()),
            Document::Yaml(text) => Ok(text.clone()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), AppError> {
        crate::config::write_text_file(path, &self.render()?)
    }
}

// ---------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------

fn json_set(doc: &mut Map<String, Value>, segs: &[&str], value: Option<Value>) {
    let (last, parents) = segs.split_last().expect("non-empty");
    let mut cur = doc;
    for seg in parents {
        if value.is_none() && !cur.get(*seg).is_some_and(Value::is_object) {
            return;
        }
        let entry = cur
            .entry(seg.to_string())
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

// ---------------------------------------------------------------------------
// TOML
// ---------------------------------------------------------------------------

/// `toml_edit` item → JSON (dates become strings).
pub fn toml_to_json(item: &toml_edit::Item) -> Value {
    match item {
        toml_edit::Item::None => Value::Null,
        toml_edit::Item::Value(v) => toml_value_to_json(v),
        toml_edit::Item::Table(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_string(), toml_to_json(v)))
                .collect(),
        ),
        toml_edit::Item::ArrayOfTables(a) => Value::Array(
            a.iter()
                .map(|t| toml_to_json(&toml_edit::Item::Table(t.clone())))
                .collect(),
        ),
    }
}

fn toml_value_to_json(v: &toml_edit::Value) -> Value {
    match v {
        toml_edit::Value::String(s) => Value::String(s.value().clone()),
        toml_edit::Value::Integer(i) => Value::from(*i.value()),
        toml_edit::Value::Float(f) => serde_json::Number::from_f64(*f.value())
            .map(Value::Number)
            .unwrap_or(Value::Null),
        toml_edit::Value::Boolean(b) => Value::Bool(*b.value()),
        toml_edit::Value::Datetime(d) => Value::String(d.value().to_string()),
        toml_edit::Value::Array(a) => Value::Array(a.iter().map(toml_value_to_json).collect()),
        toml_edit::Value::InlineTable(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_string(), toml_value_to_json(v)))
                .collect(),
        ),
    }
}

/// JSON → TOML value (`None` for null, which TOML cannot hold).
fn json_to_toml_value(v: &Value) -> Option<toml_edit::Value> {
    Some(match v {
        Value::Null => return None,
        Value::Bool(b) => (*b).into(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.into(),
            None => n.as_f64()?.into(),
        },
        Value::String(s) => s.as_str().into(),
        Value::Array(items) => {
            let mut arr = toml_edit::Array::new();
            for item in items.iter().filter_map(json_to_toml_value) {
                arr.push(item);
            }
            toml_edit::Value::Array(arr)
        }
        Value::Object(map) => {
            let mut t = toml_edit::InlineTable::new();
            for (k, v) in map {
                if let Some(v) = json_to_toml_value(v) {
                    t.insert(k, v);
                }
            }
            toml_edit::Value::InlineTable(t)
        }
    })
}

/// JSON → TOML item: objects under a real table become `[sections]`.
fn json_to_toml_item(v: &Value) -> Option<toml_edit::Item> {
    match v {
        Value::Object(map) if !map.is_empty() => {
            let mut t = toml_edit::Table::new();
            for (k, v) in map {
                if let Some(item) = json_to_toml_item(v) {
                    t.insert(k, item);
                }
            }
            Some(toml_edit::Item::Table(t))
        }
        other => json_to_toml_value(other).map(toml_edit::Item::Value),
    }
}

fn toml_set(table: &mut toml_edit::Table, segs: &[&str], value: Option<Value>) {
    let (first, rest) = segs.split_first().expect("non-empty");
    if rest.is_empty() {
        let Some(mut item) = value.as_ref().and_then(json_to_toml_item) else {
            table.remove(first);
            return;
        };
        // Replace in place: the key (with the comments before it) and the
        // spacing / trailing comment of a replaced scalar stay.
        match table.get_mut(first) {
            Some(old) => {
                if let (toml_edit::Item::Value(o), toml_edit::Item::Value(new)) = (&*old, &mut item)
                {
                    *new.decor_mut() = o.decor().clone();
                }
                *old = item;
            }
            None => {
                table.insert(first, item);
            }
        }
        return;
    }
    match table.get_mut(first) {
        Some(toml_edit::Item::Table(t)) => return toml_set(t, rest, value),
        Some(toml_edit::Item::Value(toml_edit::Value::InlineTable(t))) => {
            return inline_set(t, rest, value)
        }
        _ => {}
    }
    if value.is_none() {
        return;
    }
    let mut fresh = toml_edit::Table::new();
    fresh.set_implicit(true);
    table.insert(first, toml_edit::Item::Table(fresh));
    if let Some(toml_edit::Item::Table(t)) = table.get_mut(first) {
        toml_set(t, rest, value);
    }
}

fn inline_set(table: &mut toml_edit::InlineTable, segs: &[&str], value: Option<Value>) {
    let (first, rest) = segs.split_first().expect("non-empty");
    if rest.is_empty() {
        let Some(mut new) = value.as_ref().and_then(json_to_toml_value) else {
            table.remove(first);
            return;
        };
        match table.get_mut(first) {
            Some(old) => {
                *new.decor_mut() = old.decor().clone();
                *old = new;
            }
            None => {
                table.insert(*first, new);
            }
        }
        return;
    }
    if let Some(toml_edit::Value::InlineTable(t)) = table.get_mut(first) {
        return inline_set(t, rest, value);
    }
    if value.is_none() {
        return;
    }
    table.insert(
        *first,
        toml_edit::Value::InlineTable(toml_edit::InlineTable::new()),
    );
    if let Some(toml_edit::Value::InlineTable(t)) = table.get_mut(first) {
        inline_set(t, rest, value);
    }
}

// ---------------------------------------------------------------------------
// YAML
// ---------------------------------------------------------------------------

pub mod yaml {
    //! Line-based YAML editing for block mappings (comments kept).

    use serde_json::Value;

    use crate::error::AppError;

    /// Parse YAML text into JSON (non-string keys are stringified; an empty
    /// document is an empty object).
    pub fn parse(text: &str) -> Result<Value, String> {
        if text.trim().is_empty() {
            return Ok(Value::Object(Default::default()));
        }
        let v: serde_yaml::Value = serde_yaml::from_str(text).map_err(|e| e.to_string())?;
        match yaml_to_json(v) {
            Value::Null => Ok(Value::Object(Default::default())),
            v @ Value::Object(_) => Ok(v),
            _ => Err("the document is not a mapping".into()),
        }
    }

    fn yaml_to_json(v: serde_yaml::Value) -> Value {
        match v {
            serde_yaml::Value::Null => Value::Null,
            serde_yaml::Value::Bool(b) => Value::Bool(b),
            serde_yaml::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Value::from(i)
                } else if let Some(u) = n.as_u64() {
                    Value::from(u)
                } else {
                    n.as_f64()
                        .and_then(serde_json::Number::from_f64)
                        .map(Value::Number)
                        .unwrap_or(Value::Null)
                }
            }
            serde_yaml::Value::String(s) => Value::String(s),
            serde_yaml::Value::Sequence(items) => {
                Value::Array(items.into_iter().map(yaml_to_json).collect())
            }
            serde_yaml::Value::Mapping(m) => Value::Object(
                m.into_iter()
                    .map(|(k, v)| {
                        let key = match k {
                            serde_yaml::Value::String(s) => s,
                            other => serde_yaml::to_string(&other)
                                .unwrap_or_default()
                                .trim()
                                .to_string(),
                        };
                        (key, yaml_to_json(v))
                    })
                    .collect(),
            ),
            serde_yaml::Value::Tagged(t) => yaml_to_json(t.value),
        }
    }

    struct Line {
        indent: usize,
        /// Not blank, not a comment, not a document marker.
        content: bool,
        /// Mapping key of the line (`None` for list items and others).
        key: Option<String>,
        /// Text after `key:` without a trailing comment (empty for blocks).
        inline: String,
        /// Trailing ` # comment` of the line, if any.
        comment: Option<String>,
    }

    /// Split `rest` (the text after `key:`) into value and trailing comment.
    fn split_comment(rest: &str) -> (String, Option<String>) {
        let mut in_single = false;
        let mut in_double = false;
        let bytes: Vec<char> = rest.chars().collect();
        for (i, c) in bytes.iter().enumerate() {
            match c {
                '\'' if !in_double => in_single = !in_single,
                '"' if !in_single && (i == 0 || bytes[i - 1] != '\\') => in_double = !in_double,
                '#' if !in_single && !in_double && (i == 0 || bytes[i - 1].is_whitespace()) => {
                    let value: String = bytes[..i].iter().collect();
                    let comment: String = bytes[i..].iter().collect();
                    return (value.trim().to_string(), Some(comment));
                }
                _ => {}
            }
        }
        (rest.trim().to_string(), None)
    }

    /// The mapping key at the start of `body` and the rest after the colon.
    fn split_key(body: &str) -> Option<(String, &str)> {
        let quote = body.chars().next()?;
        if quote == '"' || quote == '\'' {
            let mut escaped = false;
            for (i, c) in body.char_indices().skip(1) {
                if quote == '"' && c == '\\' && !escaped {
                    escaped = true;
                    continue;
                }
                if c == quote && !escaped {
                    let after = &body[i + 1..];
                    let rest = after.trim_start().strip_prefix(':')?;
                    if !(rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t')) {
                        return None;
                    }
                    let key: String = serde_yaml::from_str(&body[..=i]).ok()?;
                    return Some((key, rest));
                }
                escaped = false;
            }
            return None;
        }
        if matches!(quote, '-' | '[' | '{' | '?' | '&' | '*' | '!' | '|' | '>') {
            if quote == '-' && body.len() > 1 && !body[1..].starts_with(' ') {
                // `-foo: bar` is a plain key.
            } else {
                return None;
            }
        }
        let mut search = 0;
        while let Some(pos) = body[search..].find(':') {
            let at = search + pos;
            let after = &body[at + 1..];
            if after.is_empty() || after.starts_with(' ') || after.starts_with('\t') {
                return Some((body[..at].trim_end().to_string(), after));
            }
            search = at + 1;
        }
        None
    }

    fn scan(lines: &[&str]) -> Vec<Line> {
        lines
            .iter()
            .map(|raw| {
                let trimmed = raw.trim_start_matches(' ');
                let indent = raw.len() - trimmed.len();
                let body = trimmed.trim_end();
                let marker = indent == 0 && (body.starts_with("---") || body.starts_with("..."));
                let content = !body.is_empty() && !body.starts_with('#') && !marker;
                let (key, inline, comment) = match content.then(|| split_key(body)).flatten() {
                    Some((k, rest)) => {
                        let (value, comment) = split_comment(rest);
                        (Some(k), value, comment)
                    }
                    None => (None, String::new(), None),
                };
                Line {
                    indent,
                    content,
                    key,
                    inline,
                    comment,
                }
            })
            .collect()
    }

    /// End (exclusive) of the value lines of the key on line `i`: the last
    /// content line that belongs to it, plus one.
    fn subtree_end(lines: &[Line], i: usize, end: usize) -> usize {
        let k = lines[i].indent;
        let block_value = lines[i].inline.is_empty();
        let mut last = i;
        for (j, line) in lines.iter().enumerate().take(end).skip(i + 1) {
            if !line.content {
                continue;
            }
            let compact_seq = block_value && line.indent == k && line.key.is_none();
            if line.indent <= k && !compact_seq {
                break;
            }
            last = j;
        }
        last + 1
    }

    /// Indentation of the direct children in `[start, end)`.
    fn child_indent(lines: &[Line], start: usize, end: usize) -> Option<usize> {
        lines[start..end]
            .iter()
            .find(|l| l.content)
            .map(|l| l.indent)
    }

    fn render_key(key: &str) -> String {
        let plain = !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'))
            && !key.starts_with('-');
        if plain {
            key.to_string()
        } else {
            serde_yaml::to_string(key)
                .unwrap_or_else(|_| format!("{key:?}"))
                .trim_end()
                .to_string()
        }
    }

    /// `key: value` lines at `indent`.
    fn render_entry(
        key: &str,
        value: &Value,
        indent: usize,
        comment: Option<&str>,
    ) -> Result<Vec<String>, AppError> {
        let pad = " ".repeat(indent);
        let key = render_key(key);
        let scalar_like = match value {
            Value::Object(m) => m.is_empty(),
            Value::Array(a) => a.is_empty(),
            _ => true,
        };
        let body = serde_yaml::to_string(value)
            .map_err(|e| AppError::Config(format!("YAML serialization failed: {e}")))?;
        let body = body.trim_end_matches('\n');
        let mut out = Vec::new();
        if scalar_like {
            let mut lines = body.lines();
            let first = lines.next().unwrap_or("");
            let mut line = format!("{pad}{key}: {first}");
            if let Some(c) = comment {
                line.push(' ');
                line.push_str(c);
            }
            out.push(line);
            for l in lines {
                out.push(format!("{pad}{l}"));
            }
        } else {
            out.push(format!("{pad}{key}:"));
            for l in body.lines() {
                out.push(format!("{pad}  {l}"));
            }
        }
        Ok(out)
    }

    /// Nest `value` under the remaining `segs` (`{a: {b: value}}`).
    fn nest(segs: &[&str], value: &Value) -> Value {
        segs.iter().rev().fold(value.clone(), |acc, seg| {
            let mut m = serde_json::Map::new();
            m.insert((*seg).to_string(), acc);
            Value::Object(m)
        })
    }

    fn set_value_at(target: &mut Value, segs: &[&str], value: Option<&Value>) {
        if !target.is_object() {
            *target = Value::Object(Default::default());
        }
        let map = target.as_object_mut().expect("object");
        let (first, rest) = segs.split_first().expect("non-empty");
        if rest.is_empty() {
            match value {
                Some(v) => {
                    map.insert((*first).to_string(), v.clone());
                }
                None => {
                    map.remove(*first);
                }
            }
            return;
        }
        if value.is_none() && !map.get(*first).is_some_and(Value::is_object) {
            return;
        }
        let child = map
            .entry((*first).to_string())
            .or_insert_with(|| Value::Object(Default::default()));
        set_value_at(child, rest, value);
    }

    /// Edit `lines` in the block `[start, end)` whose parent key sits at
    /// `parent_indent` (`None` for the document root). `here` is the parsed
    /// value of that block.
    fn edit(
        raw: &mut Vec<String>,
        start: usize,
        end: usize,
        parent_indent: Option<usize>,
        segs: &[&str],
        value: Option<&Value>,
        here: &Value,
    ) -> Result<(), AppError> {
        let refs: Vec<&str> = raw.iter().map(String::as_str).collect();
        let lines = scan(&refs);
        let indent = child_indent(&lines, start, end)
            .filter(|i| parent_indent.is_none_or(|p| *i > p))
            .unwrap_or_else(|| parent_indent.map_or(0, |p| p + 2));
        let (first, rest) = segs.split_first().expect("non-empty");
        let found = (start..end).find(|&i| {
            lines[i].content && lines[i].indent == indent && lines[i].key.as_deref() == Some(first)
        });
        // Insertion point: after the last content line of the block.
        let block_end = (start..end)
            .rev()
            .find(|&i| lines[i].content)
            .map_or(start, |i| i + 1);

        match found {
            Some(i) => {
                let stop = subtree_end(&lines, i, end);
                if rest.is_empty() {
                    let replacement = match value {
                        Some(v) => render_entry(
                            lines[i].key.as_deref().unwrap_or(first),
                            v,
                            indent,
                            lines[i].comment.as_deref(),
                        )?,
                        None => Vec::new(),
                    };
                    raw.splice(i..stop, replacement);
                    return Ok(());
                }
                let child = here.get(*first).cloned().unwrap_or(Value::Null);
                let mut current = child.clone();
                if value.is_none() && !current.is_object() {
                    return Ok(());
                }
                set_value_at(&mut current, rest, value);
                // A removal that empties the block leaves `key: {}`, not a
                // bare `key:` (which would read back as null).
                let emptied = value.is_none() && current.as_object().is_some_and(|m| m.is_empty());
                if !emptied
                    && lines[i].inline.is_empty()
                    && child_indent(&lines, i + 1, stop).is_some()
                {
                    return edit(raw, i + 1, stop, Some(indent), rest, value, &child);
                }
                // Flow style / scalar / emptied parent: rewrite the whole key.
                let replacement = render_entry(
                    lines[i].key.as_deref().unwrap_or(first),
                    &current,
                    indent,
                    lines[i].comment.as_deref(),
                )?;
                raw.splice(i..stop, replacement);
                Ok(())
            }
            None => {
                let Some(v) = value else {
                    return Ok(());
                };
                let new_value = nest(rest, v);
                let lines_new = render_entry(first, &new_value, indent, None)?;
                raw.splice(block_end..block_end, lines_new);
                Ok(())
            }
        }
    }

    /// Set (`Some`) or remove (`None`) the value at `segs` in YAML `text`.
    /// The edited text is parsed again; an edit that would not read back as
    /// intended is refused instead of written.
    pub fn set(text: &str, segs: &[&str], value: Option<&Value>) -> Result<String, AppError> {
        let whole = parse(text).map_err(AppError::Config)?;
        let mut raw: Vec<String> = text.lines().map(str::to_string).collect();
        let end = raw.len();
        edit(&mut raw, 0, end, None, segs, value, &whole)?;
        let mut out = raw.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        let back = parse(&out).map_err(|e| AppError::Config(format!("YAML edit failed: {e}")))?;
        let mut expected = whole;
        set_value_at(&mut expected, segs, value);
        if back != expected {
            return Err(AppError::Config(format!(
                "YAML edit of '{}' did not read back as written",
                segs.join(".")
            )));
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "formats_tests.rs"]
mod tests;
