//! Comment- and order-preserving edits of JSON / JSONC / JSON5 files.
//!
//! Extracted from the OpenClaw writer (which first used `json-five`'s
//! round-trip AST) so OpenCode (CCS-518) and Gemini `settings.json`
//! (CCS-411) can rewrite their files without dropping comments, reordering
//! keys or touching untouched values.
//!
//! The entry point is [`rewrite_preserving`]: given the current source text
//! and the desired value, it applies the minimal set of edits (insert,
//! replace, remove; objects are diffed recursively, anything else is replaced
//! whole) to the round-trip document and re-parses the result to make sure it
//! means exactly the desired value.

use json_five::rt::parser::{
    from_str as rt_from_str, JSONKeyValuePair as RtJSONKeyValuePair,
    JSONObjectContext as RtJSONObjectContext, JSONText as RtJSONText, JSONValue as RtJSONValue,
    KeyValuePairContext as RtKeyValuePairContext,
};
use serde_json::Value;

use crate::error::AppError;

/// How newly inserted keys are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyStyle {
    /// Bare identifiers where possible (JSON5 files such as `openclaw.json`).
    Json5,
    /// Always double-quoted (JSON / JSONC files read by strict parsers).
    Quoted,
}

pub(crate) fn ensure_kvp_context(pair: &mut RtJSONKeyValuePair) -> &mut RtKeyValuePairContext {
    pair.context.get_or_insert_with(|| RtKeyValuePairContext {
        wsc: (String::new(), " ".to_string(), String::new(), None),
    })
}

pub(crate) fn extract_trailing_indent(separator_ws: &str) -> String {
    separator_ws
        .rsplit_once('\n')
        .map(|(_, tail)| tail.to_string())
        .unwrap_or_default()
}

pub(crate) fn derive_closing_ws_from_separator(separator_ws: &str) -> String {
    let Some((prefix, indent)) = separator_ws.rsplit_once('\n') else {
        return String::new();
    };

    let reduced_indent = if indent.ends_with('\t') {
        &indent[..indent.len().saturating_sub(1)]
    } else if indent.ends_with("  ") {
        &indent[..indent.len().saturating_sub(2)]
    } else if indent.ends_with(' ') {
        &indent[..indent.len().saturating_sub(1)]
    } else {
        indent
    };

    format!("{prefix}\n{reduced_indent}")
}

pub(crate) fn derive_entry_separator(leading_ws: &str) -> String {
    if leading_ws.is_empty() {
        return String::new();
    }

    if leading_ws.contains('\n') {
        return format!("\n{}", extract_trailing_indent(leading_ws));
    }

    String::new()
}

pub(crate) fn value_to_rt_value(
    value: &Value,
    parent_indent: &str,
) -> Result<RtJSONValue, AppError> {
    // `json-five` 0.3.1 can panic when pretty-printing nested empty maps/arrays.
    // Serialize with `serde_json` instead; the resulting JSON is valid JSON5 and
    // can still be parsed back into the round-trip AST we use for insertion.
    let source = serde_json::to_string_pretty(value)
        .map_err(|e| AppError::Config(format!("Failed to serialize JSON section: {e}")))?;

    let adjusted = reindent_json5_block(&source, parent_indent);
    let text = rt_from_str(&adjusted).map_err(|e| {
        AppError::Config(format!(
            "Failed to parse generated JSON5 section: {}",
            e.message
        ))
    })?;
    Ok(text.value)
}

pub(crate) fn reindent_json5_block(source: &str, parent_indent: &str) -> String {
    let normalized = normalize_json_five_output(source);
    if parent_indent.is_empty() || !normalized.contains('\n') {
        return normalized;
    }

    let mut lines = normalized.lines();
    let Some(first_line) = lines.next() else {
        return String::new();
    };

    let mut result = String::from(first_line);
    for line in lines {
        result.push('\n');
        result.push_str(parent_indent);
        result.push_str(line);
    }
    result
}

pub(crate) fn normalize_json_five_output(source: &str) -> String {
    source.replace("\\/", "/")
}

pub(crate) fn make_pair(
    key: &str,
    value: RtJSONValue,
    closing_ws: String,
    style: KeyStyle,
) -> RtJSONKeyValuePair {
    RtJSONKeyValuePair {
        key: make_json5_key(key, style),
        value,
        context: Some(RtKeyValuePairContext {
            wsc: (String::new(), " ".to_string(), closing_ws, None),
        }),
    }
}

pub(crate) fn make_json5_key(key: &str, style: KeyStyle) -> RtJSONValue {
    if style == KeyStyle::Json5 && is_identifier_key(key) {
        RtJSONValue::Identifier(key.to_string())
    } else {
        // Escape like JSON: the round-trip AST stores strings as source text.
        let quoted = serde_json::to_string(key).unwrap_or_else(|_| format!("\"{key}\""));
        RtJSONValue::DoubleQuotedString(quoted[1..quoted.len() - 1].to_string())
    }
}

pub(crate) fn is_identifier_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };

    matches!(first, 'a'..='z' | 'A'..='Z' | '_' | '$')
        && chars.all(|ch| matches!(ch, 'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '$'))
}

/// The key as written in the source (escape sequences are not decoded; keys
/// cc-switch looks up are plain).
pub(crate) fn json5_key_name(key: &RtJSONValue) -> Option<&str> {
    match key {
        RtJSONValue::Identifier(name)
        | RtJSONValue::DoubleQuotedString(name)
        | RtJSONValue::SingleQuotedString(name) => Some(name),
        _ => None,
    }
}

/// Sets `key` in the object `obj` to `value`: replaces the value of an
/// existing entry in place, or appends a new entry with indentation derived
/// from its siblings. `parent_indent` is the indentation of the line holding
/// the object's closing brace (empty for the root).
pub(crate) fn set_object_entry(
    obj: &mut RtJSONValue,
    key: &str,
    value: &Value,
    parent_indent: &str,
    style: KeyStyle,
) -> Result<(), AppError> {
    let RtJSONValue::JSONObject {
        key_value_pairs,
        context,
    } = obj
    else {
        return Err(AppError::Config(
            "Config root must be a JSON object".to_string(),
        ));
    };

    if key_value_pairs.is_empty()
        && context
            .as_ref()
            .map(|ctx| ctx.wsc.0.is_empty())
            .unwrap_or(true)
    {
        *context = Some(RtJSONObjectContext {
            wsc: (format!("\n{parent_indent}  "),),
        });
    }

    let leading_ws = context
        .as_ref()
        .map(|ctx| ctx.wsc.0.clone())
        .unwrap_or_default();
    let entry_separator_ws = derive_entry_separator(&leading_ws);
    let child_indent = extract_trailing_indent(&leading_ws);
    let new_value = value_to_rt_value(value, &child_indent)?;

    if let Some(existing) = key_value_pairs
        .iter_mut()
        .find(|pair| json5_key_name(&pair.key) == Some(key))
    {
        existing.value = new_value;
        return Ok(());
    }

    let new_pair = if let Some(last_pair) = key_value_pairs.last_mut() {
        let last_ctx = ensure_kvp_context(last_pair);
        let closing_ws = if let Some(after_comma) = last_ctx.wsc.3.clone() {
            last_ctx.wsc.3 = Some(entry_separator_ws.clone());
            after_comma
        } else {
            let closing_ws = std::mem::take(&mut last_ctx.wsc.2);
            last_ctx.wsc.3 = Some(entry_separator_ws.clone());
            closing_ws
        };

        make_pair(key, new_value, closing_ws, style)
    } else {
        make_pair(
            key,
            new_value,
            derive_closing_ws_from_separator(&leading_ws),
            style,
        )
    };

    key_value_pairs.push(new_pair);
    Ok(())
}

/// Removes `key` from the object, keeping the surrounding layout valid (no
/// dangling comma before the closing brace). Comments written directly
/// before the removed entry go with it. Returns whether an entry was removed.
pub(crate) fn remove_object_entry(obj: &mut RtJSONValue, key: &str) -> bool {
    let RtJSONValue::JSONObject {
        key_value_pairs,
        context,
    } = obj
    else {
        return false;
    };
    let Some(index) = key_value_pairs
        .iter()
        .position(|pair| json5_key_name(&pair.key) == Some(key))
    else {
        return false;
    };

    let mut removed = key_value_pairs.remove(index);
    let removed_ctx = ensure_kvp_context(&mut removed).clone();
    let is_last = index == key_value_pairs.len();

    if key_value_pairs.is_empty() {
        // `{ a: 1 }` -> `{}`
        *context = Some(RtJSONObjectContext {
            wsc: (String::new(),),
        });
        return true;
    }

    if is_last {
        // The new last entry inherits the closing whitespace and the
        // trailing-comma style of the removed one; its own same-line trailing
        // comment stays, the removed entry's comments go.
        let prev = key_value_pairs
            .last_mut()
            .expect("non-empty after the check above");
        let prev_ctx = ensure_kvp_context(prev);
        let prev_after_comma = prev_ctx.wsc.3.take().unwrap_or_default();
        match removed_ctx.wsc.3 {
            Some(after_comma) => {
                prev_ctx.wsc.3 = Some(join_ws(
                    same_line_part(&prev_after_comma),
                    after_first_line(&after_comma),
                ));
            }
            None => {
                let tail = join_ws(
                    same_line_part(&prev_after_comma),
                    after_first_line(&removed_ctx.wsc.2),
                );
                prev_ctx.wsc.2.push_str(&tail);
            }
        }
    } else {
        // The whitespace that led into the removed entry is replaced by the
        // whitespace that led into the next one (which may hold that entry's
        // own comments); a same-line comment of the previous entry stays.
        let next_leading = removed_ctx.wsc.3.unwrap_or_default();
        if index == 0 {
            let leading = context
                .as_ref()
                .map(|ctx| ctx.wsc.0.clone())
                .unwrap_or_default();
            *context = Some(RtJSONObjectContext {
                wsc: (join_ws(
                    same_line_part(&leading),
                    after_first_line(&next_leading),
                ),),
            });
        } else {
            let prev_ctx = ensure_kvp_context(&mut key_value_pairs[index - 1]);
            let prev_after_comma = prev_ctx.wsc.3.take().unwrap_or_default();
            prev_ctx.wsc.3 = Some(join_ws(
                same_line_part(&prev_after_comma),
                after_first_line(&next_leading),
            ));
        }
    }
    true
}

/// Text before the first newline of a whitespace/comment run: a comment on
/// the same line as the preceding value. Empty for single-line runs and for
/// an unterminated block comment.
fn same_line_part(ws: &str) -> &str {
    match ws.find('\n') {
        Some(idx) => {
            let part = &ws[..idx];
            if part.matches("/*").count() > part.matches("*/").count() {
                ""
            } else {
                part
            }
        }
        None => "",
    }
}

/// The run from its first newline on (comments on their own lines and the
/// indentation of what follows), or the whole run when it has no newline.
fn after_first_line(ws: &str) -> &str {
    match ws.find('\n') {
        Some(idx) => {
            let head = &ws[..idx];
            if head.matches("/*").count() > head.matches("*/").count() {
                // A block comment spans the newline: keep the run whole.
                ws
            } else {
                &ws[idx..]
            }
        }
        None => ws,
    }
}

fn join_ws(same_line: &str, rest: &str) -> String {
    let mut joined = same_line.to_string();
    if same_line.contains("//") && !rest.starts_with('\n') {
        joined.push('\n');
    }
    joined.push_str(rest);
    joined
}

fn object_child_indent(obj: &RtJSONValue, parent_indent: &str) -> String {
    if let RtJSONValue::JSONObject {
        key_value_pairs,
        context,
    } = obj
    {
        let leading = context.as_ref().map(|ctx| ctx.wsc.0.as_str()).unwrap_or("");
        if !key_value_pairs.is_empty() && leading.contains('\n') {
            return extract_trailing_indent(leading);
        }
    }
    format!("{parent_indent}  ")
}

/// Edits `rt` (whose meaning is `old`) so that it means `new`, touching as
/// little as possible: objects are diffed key by key and recursively,
/// everything else is replaced whole.
pub(crate) fn apply_value_diff(
    rt: &mut RtJSONValue,
    old: &Value,
    new: &Value,
    indent: &str,
    style: KeyStyle,
) -> Result<(), AppError> {
    if old == new {
        return Ok(());
    }
    let (Some(old_map), Some(new_map), true) = (
        old.as_object(),
        new.as_object(),
        matches!(rt, RtJSONValue::JSONObject { .. }),
    ) else {
        *rt = value_to_rt_value(new, indent)?;
        return Ok(());
    };

    for key in old_map.keys() {
        if !new_map.contains_key(key) {
            remove_object_entry(rt, key);
        }
    }

    let child_indent = object_child_indent(rt, indent);
    for (key, new_value) in new_map {
        match old_map.get(key) {
            Some(old_value) if old_value == new_value => {}
            Some(old_value) => {
                let RtJSONValue::JSONObject {
                    key_value_pairs, ..
                } = rt
                else {
                    return Err(AppError::Config("Config value must be an object".into()));
                };
                // Last occurrence wins, as in the parsed value.
                match key_value_pairs
                    .iter_mut()
                    .rev()
                    .find(|pair| json5_key_name(&pair.key) == Some(key.as_str()))
                {
                    Some(pair) => apply_value_diff(
                        &mut pair.value,
                        old_value,
                        new_value,
                        &child_indent,
                        style,
                    )?,
                    None => set_object_entry(rt, key, new_value, indent, style)?,
                }
            }
            None => set_object_entry(rt, key, new_value, indent, style)?,
        }
    }
    Ok(())
}

/// Marker inserted into block-comment terminators before handing the text to
/// `json-five`. Its tokenizer ends a block-comment token *at* the closing
/// `/` but slices the token text with an exclusive end, so `/* x */` is
/// rendered back as `/* x *` and the document no longer parses. Turning each
/// terminator `*/` into `*<marker>*/` makes the dropped character the extra
/// `/`; [`render_rt`] then maps `*<marker>*` back to `*/`.
const BLOCK_COMMENT_MARKER: char = '\u{E000}';

fn protect_block_comments(source: &str) -> Result<String, AppError> {
    if source.contains(BLOCK_COMMENT_MARKER) {
        return Err(AppError::Config(
            "Config contains an unsupported private-use character (U+E000)".to_string(),
        ));
    }
    #[derive(PartialEq)]
    enum State {
        Normal,
        Str(char),
        LineComment,
        BlockComment,
    }
    let mut out = String::with_capacity(source.len() + 16);
    let mut state = State::Normal;
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match state {
            State::Normal => {
                out.push(c);
                match c {
                    '"' | '\'' => state = State::Str(c),
                    '/' => match chars.peek() {
                        Some('/') => {
                            out.push(chars.next().expect("peeked"));
                            state = State::LineComment;
                        }
                        Some('*') => {
                            out.push(chars.next().expect("peeked"));
                            state = State::BlockComment;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            State::Str(quote) => {
                out.push(c);
                if c == '\\' {
                    if let Some(escaped) = chars.next() {
                        out.push(escaped);
                    }
                } else if c == quote {
                    state = State::Normal;
                }
            }
            State::LineComment => {
                out.push(c);
                if c == '\n' || c == '\r' {
                    state = State::Normal;
                }
            }
            State::BlockComment => {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    out.push('*');
                    out.push(BLOCK_COMMENT_MARKER);
                    out.push_str("*/");
                    state = State::Normal;
                } else {
                    out.push(c);
                }
            }
        }
    }
    Ok(out)
}

/// Parses `source` into the round-trip AST, working around the block-comment
/// bug described at [`BLOCK_COMMENT_MARKER`].
pub(crate) fn parse_rt(source: &str) -> Result<RtJSONText, AppError> {
    let protected = protect_block_comments(source)?;
    rt_from_str(&protected).map_err(|e| {
        AppError::Config(format!(
            "Failed to parse config as a round-trip document: {}",
            e.message
        ))
    })
}

/// Renders an AST produced by [`parse_rt`] back to text.
pub(crate) fn render_rt(text: &RtJSONText) -> String {
    let marker = format!("*{BLOCK_COMMENT_MARKER}*");
    text.to_string().replace(&marker, "*/")
}

/// Parses `source` as JSON5 (a superset of JSON and JSONC).
pub(crate) fn parse_value(source: &str) -> Result<Value, String> {
    json5::from_str::<Value>(source).map_err(|e| e.to_string())
}

/// A JSON5 parse failure with its one-based position, when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParseFailure {
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

/// Like [`parse_value`], keeping the line/column of the failure.
pub(crate) fn parse_value_located(source: &str) -> Result<Value, ParseFailure> {
    json5::from_str::<Value>(source).map_err(|e| {
        let json5::Error::Message { msg, location } = e;
        ParseFailure {
            message: msg,
            line: location.as_ref().map(|l| l.line),
            column: location.as_ref().map(|l| l.column),
        }
    })
}

/// Rewrites `source` so that it means `new`, preserving comments, key order
/// and formatting of everything that does not change. The result is
/// re-parsed and must equal `new`, otherwise an error is returned and nothing
/// should be written.
pub(crate) fn rewrite_preserving(
    source: &str,
    new: &Value,
    style: KeyStyle,
) -> Result<String, AppError> {
    let old = parse_value(source)
        .map_err(|e| AppError::Config(format!("Failed to parse config: {e}")))?;
    let mut text = parse_rt(source)?;
    if render_rt(&text) != source {
        return Err(AppError::Config(
            "Config cannot be edited without losing formatting, not writing it".to_string(),
        ));
    }
    apply_value_diff(&mut text.value, &old, new, "", style)?;
    let output = render_rt(&text);
    let reparsed = parse_value(&output).map_err(|e| {
        AppError::Config(format!(
            "Rewritten config does not parse, not writing it: {e}"
        ))
    })?;
    if &reparsed != new {
        return Err(AppError::Config(
            "Rewritten config does not match the intended content, not writing it".to_string(),
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const COMMENTED: &str = r#"{
  // schema first
  "$schema": "https://opencode.ai/config.json",
  /* providers */
  "provider": {
    "a": { "npm": "x" }, // keep me
    "b": {
      "npm": "y"
    }
  },
  "plugin": ["p1"]
}
"#;

    #[test]
    fn unchanged_value_round_trips_byte_for_byte() {
        let value = parse_value(COMMENTED).unwrap();
        assert_eq!(
            rewrite_preserving(COMMENTED, &value, KeyStyle::Quoted).unwrap(),
            COMMENTED
        );
    }

    #[test]
    fn insert_nested_keeps_comments_and_order() {
        let mut value = parse_value(COMMENTED).unwrap();
        value["provider"]["c"] = json!({"npm": "z"});
        let out = rewrite_preserving(COMMENTED, &value, KeyStyle::Quoted).unwrap();
        assert_eq!(
            out,
            r#"{
  // schema first
  "$schema": "https://opencode.ai/config.json",
  /* providers */
  "provider": {
    "a": { "npm": "x" }, // keep me
    "b": {
      "npm": "y"
    },
    "c": {
      "npm": "z"
    }
  },
  "plugin": ["p1"]
}
"#
        );
    }

    #[test]
    fn remove_middle_and_last_entries_stays_valid_json() {
        let mut value = parse_value(COMMENTED).unwrap();
        value["provider"].as_object_mut().unwrap().remove("b");
        value.as_object_mut().unwrap().remove("plugin");
        let out = rewrite_preserving(COMMENTED, &value, KeyStyle::Quoted).unwrap();
        assert_eq!(
            out,
            r#"{
  // schema first
  "$schema": "https://opencode.ai/config.json",
  /* providers */
  "provider": {
    "a": { "npm": "x" } // keep me
  }
}
"#
        );
        // Still strict JSON once comments are stripped: no dangling commas.
        assert!(!out.contains(",\n}") && !out.contains(", //"));
    }

    #[test]
    fn remove_first_entry_drops_its_comment_keeps_next() {
        let source = "{\n  // about a\n  \"a\": 1,\n  // about b\n  \"b\": 2\n}\n";
        let out = rewrite_preserving(source, &json!({"b": 2}), KeyStyle::Quoted).unwrap();
        assert_eq!(out, "{\n  // about b\n  \"b\": 2\n}\n");
    }

    #[test]
    fn replace_scalar_and_empty_object_insert() {
        let source = "{\n  \"a\": 1, // one\n  \"o\": {}\n}\n";
        let out = rewrite_preserving(source, &json!({"a": 2, "o": {"k": "v"}}), KeyStyle::Quoted)
            .unwrap();
        assert_eq!(
            out,
            "{\n  \"a\": 2, // one\n  \"o\": {\n    \"k\": \"v\"\n  }\n}\n"
        );
    }

    #[test]
    fn block_comments_survive_and_comment_markers_in_strings_are_untouched() {
        let source = r#"{
  /* a ** b */ "a": "/* not a comment */", /**/
  "b": 1 /* tail */
}
"#;
        let value = parse_value(source).unwrap();
        assert_eq!(
            rewrite_preserving(source, &value, KeyStyle::Quoted).unwrap(),
            source
        );
        let out = rewrite_preserving(
            source,
            &json!({"a": "/* not a comment */", "b": 2}),
            KeyStyle::Quoted,
        )
        .unwrap();
        assert_eq!(
            out,
            r#"{
  /* a ** b */ "a": "/* not a comment */", /**/
  "b": 2 /* tail */
}
"#
        );
    }

    #[test]
    fn quoted_style_never_writes_bare_keys() {
        let out = rewrite_preserving("{}", &json!({"plain": 1}), KeyStyle::Quoted).unwrap();
        assert!(out.contains("\"plain\""), "{out}");
        let out = rewrite_preserving("{}", &json!({"plain": 1}), KeyStyle::Json5).unwrap();
        assert!(out.contains("plain:"), "{out}");
    }

    #[test]
    fn keys_needing_escapes_are_quoted_correctly() {
        let out = rewrite_preserving("{}", &json!({"we\"ird": 1}), KeyStyle::Quoted).unwrap();
        assert_eq!(parse_value(&out).unwrap(), json!({"we\"ird": 1}));
    }
}
