//! The one tool-schema cleaner of the bridges (REF-04).
//!
//! Anthropic tools carry JSON Schema `input_schema`s that each upstream
//! accepts only partly. There used to be two independent cleaners
//! (`transform::clean_schema` for OpenAI-style targets and
//! `gemini_schema::normalize_json_schema` + `ensure_object_schema` for
//! Gemini); both are now [`clean`] with the target's [`SchemaRules`].

use serde_json::{json, Value};

/// How the root schema is completed to the `type: "object"` every target
/// requires for function parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RootObject {
    /// Before cleaning: a root without `type` becomes `{type: object}` (with
    /// `properties: {}` if it had none). An explicit non-object type is kept.
    DefaultMissingType,
    /// After cleaning: `type` defaults to `object`, and any object root gets
    /// `properties: {}` if it had none.
    EnsureObject,
}

/// What one target accepts.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SchemaRules {
    /// Keys removed from every schema node.
    pub strip_keys: &'static [&'static str],
    /// Remove `format: "uri"` from every schema node.
    pub strip_uri_format: bool,
    /// Keys holding one sub-schema to clean recursively (`properties` values
    /// are always cleaned).
    pub nested_schema_keys: &'static [&'static str],
    /// Keys holding an array of sub-schemas to clean recursively.
    pub nested_schema_list_keys: &'static [&'static str],
    /// Clean every element when a (sub-)schema is itself a JSON array.
    pub walk_arrays: bool,
    pub root: RootObject,
}

/// OpenAI Chat / Responses function parameters.
pub(crate) const OPENAI: SchemaRules = SchemaRules {
    strip_keys: &[],
    strip_uri_format: true,
    nested_schema_keys: &["items"],
    nested_schema_list_keys: &[],
    walk_arrays: false,
    root: RootObject::DefaultMissingType,
};

/// Gemini `FunctionDeclaration` parameters (both the `parameters` and the
/// `parametersJsonSchema` channel; `gemini_schema` picks the channel).
pub(crate) const GEMINI: SchemaRules = SchemaRules {
    strip_keys: &["$schema", "$id"],
    strip_uri_format: false,
    nested_schema_keys: &["items", "not", "if", "then", "else", "additionalProperties"],
    nested_schema_list_keys: &["anyOf", "oneOf", "allOf", "prefixItems"],
    walk_arrays: true,
    root: RootObject::EnsureObject,
};

/// Clean a tool `input_schema` for the target described by `rules`.
pub(crate) fn clean(schema: Value, rules: &SchemaRules) -> Value {
    let schema = walk(schema, rules, true);
    match rules.root {
        RootObject::DefaultMissingType => schema,
        RootObject::EnsureObject => ensure_object(schema),
    }
}

fn walk(mut schema: Value, rules: &SchemaRules, is_root: bool) -> Value {
    if let Value::Array(values) = schema {
        if !rules.walk_arrays {
            return Value::Array(values);
        }
        return Value::Array(
            values
                .into_iter()
                .map(|value| walk(value, rules, false))
                .collect(),
        );
    }
    let Some(obj) = schema.as_object_mut() else {
        return schema;
    };

    if is_root && rules.root == RootObject::DefaultMissingType {
        let missing_type = !obj.contains_key("type");
        if missing_type {
            obj.insert("type".to_string(), json!("object"));
        }
        if missing_type && !obj.contains_key("properties") {
            obj.insert("properties".to_string(), json!({}));
        }
    }

    for key in rules.strip_keys {
        obj.remove(*key);
    }
    if rules.strip_uri_format && obj.get("format").and_then(|v| v.as_str()) == Some("uri") {
        obj.remove("format");
    }

    if let Some(properties) = obj.get_mut("properties").and_then(|v| v.as_object_mut()) {
        for value in properties.values_mut() {
            *value = walk(value.clone(), rules, false);
        }
    }
    for key in rules.nested_schema_keys {
        if let Some(value) = obj.get_mut(*key) {
            *value = walk(value.clone(), rules, false);
        }
    }
    for key in rules.nested_schema_list_keys {
        if let Some(values) = obj.get_mut(*key).and_then(|value| value.as_array_mut()) {
            for value in values.iter_mut() {
                *value = walk(value.clone(), rules, false);
            }
        }
    }
    schema
}

/// Vertex AI rejects FunctionDeclarations whose `parameters` schema lacks an
/// explicit `type: "object"`; Anthropic tools sometimes arrive with empty or
/// type-less `input_schema` (e.g. no-argument tools like Claude Code's
/// `TodoRead`). References: google-gemini/generative-ai-python#423,
/// BerriAI/litellm#5055.
fn ensure_object(schema: Value) -> Value {
    match schema {
        Value::Object(mut obj) => {
            obj.entry("type".to_string())
                .or_insert_with(|| json!("object"));
            if obj.get("type").and_then(|v| v.as_str()) == Some("object") {
                obj.entry("properties".to_string())
                    .or_insert_with(|| json!({}));
            }
            Value::Object(obj)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_rules_default_root_and_strip_uri_formats() {
        let cleaned = clean(
            json!({"properties": {"u": {"type": "string", "format": "uri"}, "l": {"type": "array", "items": {"format": "uri", "$id": "kept"}}}}),
            &OPENAI,
        );
        assert_eq!(
            cleaned,
            json!({"properties": {"u": {"type": "string"}, "l": {"type": "array", "items": {"$id": "kept"}}}, "type": "object"})
        );
        // Only the root is defaulted; an explicit root type is kept.
        assert_eq!(
            clean(json!({"type": "string"}), &OPENAI),
            json!({"type": "string"})
        );
        assert_eq!(
            clean(json!({}), &OPENAI),
            json!({"type": "object", "properties": {}})
        );
    }

    #[test]
    fn gemini_rules_strip_ids_everywhere_and_ensure_object() {
        let cleaned = clean(
            json!({"$schema": "x", "properties": {"a": {"$id": "a", "format": "uri", "oneOf": [{"$id": "b"}]}}, "additionalProperties": {"$schema": "y"}}),
            &GEMINI,
        );
        assert_eq!(
            cleaned,
            json!({"properties": {"a": {"format": "uri", "oneOf": [{}]}}, "additionalProperties": {}, "type": "object"})
        );
        assert_eq!(
            clean(json!({"type": "object"}), &GEMINI),
            json!({"type": "object", "properties": {}})
        );
        assert_eq!(
            clean(json!({"type": "string"}), &GEMINI),
            json!({"type": "string"})
        );
        assert_eq!(clean(json!("x"), &GEMINI), json!("x"));
    }
}
