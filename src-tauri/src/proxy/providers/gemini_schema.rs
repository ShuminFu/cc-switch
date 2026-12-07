//! Gemini tool schema helpers.
//!
//! Gemini `FunctionDeclaration` supports two schema channels:
//! - `parameters`: a restricted `Schema` subset
//! - `parametersJsonSchema`: richer JSON Schema via arbitrary JSON `Value`
//!
//! Anthropic tool schemas are closer to JSON Schema, so we choose the richer
//! channel when unsupported `Schema` fields are present.

use serde_json::{json, Map, Value};

#[derive(Debug, Clone, PartialEq)]
pub enum GeminiFunctionParameters {
    Schema(Value),
    JsonSchema(Value),
}

pub fn build_gemini_function_parameters(input_schema: Value) -> GeminiFunctionParameters {
    let schema = ensure_object_schema(normalize_json_schema(input_schema));

    if requires_parameters_json_schema(&schema) {
        GeminiFunctionParameters::JsonSchema(schema)
    } else {
        GeminiFunctionParameters::Schema(to_gemini_schema(schema))
    }
}

/// Vertex AI rejects FunctionDeclarations whose `parameters` schema lacks an
/// explicit `type: "object"`, returning:
///
/// > functionDeclaration parameters schema should be of type OBJECT.
///
/// Anthropic tools sometimes arrive with empty or type-less `input_schema`
/// (e.g. no-argument tools like Claude Code's `TodoRead`). Normalize those to
/// `{type: "object", properties: {}}` so the Gemini upstream accepts them.
///
/// References: google-gemini/generative-ai-python#423, BerriAI/litellm#5055.
fn ensure_object_schema(schema: Value) -> Value {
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

fn normalize_json_schema(schema: Value) -> Value {
    match schema {
        Value::Object(mut obj) => {
            obj.remove("$schema");
            obj.remove("$id");

            if let Some(properties) = obj
                .get_mut("properties")
                .and_then(|value| value.as_object_mut())
            {
                for value in properties.values_mut() {
                    *value = normalize_json_schema(value.clone());
                }
            }

            if let Some(items) = obj.get_mut("items") {
                *items = normalize_json_schema(items.clone());
            }

            for key in ["anyOf", "oneOf", "allOf", "prefixItems"] {
                if let Some(values) = obj.get_mut(key).and_then(|value| value.as_array_mut()) {
                    for value in values.iter_mut() {
                        *value = normalize_json_schema(value.clone());
                    }
                }
            }

            for key in ["not", "if", "then", "else", "additionalProperties"] {
                if let Some(value) = obj.get_mut(key) {
                    *value = normalize_json_schema(value.clone());
                }
            }

            Value::Object(obj)
        }
        Value::Array(values) => {
            Value::Array(values.into_iter().map(normalize_json_schema).collect())
        }
        other => other,
    }
}

fn requires_parameters_json_schema(schema: &Value) -> bool {
    match schema {
        Value::Object(obj) => object_requires_parameters_json_schema(obj),
        Value::Array(values) => values.iter().any(requires_parameters_json_schema),
        _ => false,
    }
}

fn object_requires_parameters_json_schema(obj: &Map<String, Value>) -> bool {
    for (key, value) in obj {
        match key.as_str() {
            "type" => {
                if value.is_array() {
                    return true;
                }
            }
            "title" | "description" | "nullable" | "maxItems" | "minItems" | "required"
            | "minProperties" | "maxProperties" | "minLength" | "maxLength" | "pattern"
            | "example" | "propertyOrdering" | "default" | "minimum" | "maximum" => {}
            // `Schema.enum` is a repeated string field: numeric, boolean or
            // `null` members (pydantic `Literal[1, 2]`, `Optional[Literal[..]]`)
            // and enums on a non-string type fail request parsing.
            "enum" => {
                let Some(values) = value.as_array() else {
                    return true;
                };
                if values.iter().any(|value| !value.is_string()) {
                    return true;
                }
                match obj.get("type") {
                    None => {}
                    Some(Value::String(type_name)) if type_name == "string" => {}
                    Some(_) => return true,
                }
            }
            // Only the formats the restricted Schema has documented per type
            // stay on `parameters`; anything else (`uri`, `email`, `uuid`, ...)
            // is routed to `parametersJsonSchema` to be safe.
            "format" => {
                if !is_supported_schema_format(obj.get("type"), value) {
                    return true;
                }
            }
            "properties" => {
                let Some(properties) = value.as_object() else {
                    return true;
                };
                // Boolean subschemas (`"x": true`) are not valid `Schema`s.
                if properties
                    .values()
                    .any(|value| !value.is_object() || requires_parameters_json_schema(value))
                {
                    return true;
                }
            }
            "items" => {
                if !value.is_object() || requires_parameters_json_schema(value) {
                    return true;
                }
            }
            "anyOf" => {
                let Some(values) = value.as_array() else {
                    return true;
                };
                if values
                    .iter()
                    .any(|value| !value.is_object() || requires_parameters_json_schema(value))
                {
                    return true;
                }
            }
            // JSON Schema keywords that Gemini `parameters` does not accept.
            "$ref"
            | "$defs"
            | "definitions"
            | "additionalProperties"
            | "unevaluatedProperties"
            | "patternProperties"
            | "oneOf"
            | "allOf"
            | "const"
            | "not"
            | "if"
            | "then"
            | "else"
            | "dependentRequired"
            | "dependentSchemas"
            | "contains"
            | "minContains"
            | "maxContains"
            | "prefixItems"
            | "exclusiveMinimum"
            | "exclusiveMaximum"
            | "multipleOf"
            | "examples" => return true,
            // Be conservative for unknown keywords.
            _ => return true,
        }
    }

    false
}

/// Whether `format` is one the restricted `Schema` accepts for the node's
/// `type`: `enum` / `date-time` on strings, `int32` / `int64` on integers,
/// `float` / `double` on numbers.
fn is_supported_schema_format(type_value: Option<&Value>, format: &Value) -> bool {
    let (Some(type_name), Some(format)) = (type_value.and_then(Value::as_str), format.as_str())
    else {
        return false;
    };
    matches!(
        (type_name, format),
        ("string", "enum" | "date-time")
            | ("integer", "int32" | "int64")
            | ("number", "float" | "double")
    )
}

fn to_gemini_schema(schema: Value) -> Value {
    match schema {
        Value::Object(obj) => {
            let mut result = Map::new();

            for (key, value) in obj {
                match key.as_str() {
                    "type" | "format" | "title" | "description" | "nullable" | "enum"
                    | "maxItems" | "minItems" | "required" | "minProperties" | "maxProperties"
                    | "minLength" | "maxLength" | "pattern" | "example" | "propertyOrdering"
                    | "default" | "minimum" | "maximum" => {
                        result.insert(key, value);
                    }
                    "properties" => {
                        if let Some(properties) = value.as_object() {
                            let converted = properties
                                .iter()
                                .map(|(name, property_schema)| {
                                    (name.clone(), to_gemini_schema(property_schema.clone()))
                                })
                                .collect();
                            result.insert("properties".to_string(), Value::Object(converted));
                        }
                    }
                    "items" if value.is_object() => {
                        result.insert("items".to_string(), to_gemini_schema(value));
                    }
                    "anyOf" => {
                        if let Some(values) = value.as_array() {
                            result.insert(
                                "anyOf".to_string(),
                                Value::Array(
                                    values
                                        .iter()
                                        .map(|value| to_gemini_schema(value.clone()))
                                        .collect(),
                                ),
                            );
                        }
                    }
                    _ => {}
                }
            }

            Value::Object(result)
        }
        other => other,
    }
}

pub fn build_gemini_function_declaration(
    name: &str,
    description: Option<&str>,
    input_schema: Value,
) -> Value {
    let mut declaration = Map::new();
    declaration.insert("name".to_string(), json!(name));
    declaration.insert("description".to_string(), json!(description.unwrap_or("")));

    match build_gemini_function_parameters(input_schema) {
        GeminiFunctionParameters::Schema(schema) => {
            declaration.insert("parameters".to_string(), schema);
        }
        GeminiFunctionParameters::JsonSchema(schema) => {
            declaration.insert("parametersJsonSchema".to_string(), schema);
        }
    }

    Value::Object(declaration)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_schema_for_simple_openapi_subset() {
        let schema = json!({
            "type": "object",
            "properties": {
                "city": { "type": "string", "description": "Target city" }
            },
            "required": ["city"]
        });

        let result = build_gemini_function_declaration("weather", Some("Weather lookup"), schema);

        assert!(result.get("parameters").is_some());
        assert!(result.get("parametersJsonSchema").is_none());
        assert_eq!(result["parameters"]["properties"]["city"]["type"], "string");
    }

    #[test]
    fn uses_parameters_json_schema_for_additional_properties() {
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "properties": {
                "city": { "type": "string" }
            },
            "required": ["city"],
            "additionalProperties": false
        });

        let result = build_gemini_function_declaration("weather", Some("Weather lookup"), schema);

        assert!(result.get("parameters").is_none());
        assert!(result.get("parametersJsonSchema").is_some());
        assert!(result["parametersJsonSchema"].get("$schema").is_none());
        assert_eq!(
            result["parametersJsonSchema"]["additionalProperties"],
            false
        );
    }

    #[test]
    fn uses_parameters_json_schema_for_one_of() {
        let schema = json!({
            "type": "object",
            "properties": {
                "target": {
                    "oneOf": [
                        { "type": "string" },
                        { "type": "integer" }
                    ]
                }
            }
        });

        let result = build_gemini_function_declaration("search", Some("Search"), schema);

        assert!(result.get("parameters").is_none());
        assert!(result.get("parametersJsonSchema").is_some());
    }

    /// Regression for P2 (Vertex AI rejecting empty schemas): zero-argument
    /// Anthropic tools (no `input_schema`) must produce `parameters` with an
    /// explicit `type: "object"` and an empty `properties` map so the Gemini
    /// upstream does not return `schema should be of type OBJECT`.
    #[test]
    fn empty_input_schema_produces_explicit_object_type() {
        let result = build_gemini_function_declaration("ping", Some("no-arg"), json!({}));

        assert_eq!(result["parameters"]["type"], "object");
        assert!(result["parameters"]["properties"].is_object());
    }

    /// A schema that carries descriptive fields but no `type` is still a
    /// zero-arg object for Gemini purposes — promote it explicitly.
    #[test]
    fn input_schema_missing_type_is_promoted_to_object() {
        let result = build_gemini_function_declaration(
            "noop",
            None,
            json!({ "description": "does nothing" }),
        );

        assert_eq!(result["parameters"]["type"], "object");
        assert!(result["parameters"]["properties"].is_object());
    }

    /// Defensive: an atomic (non-object) schema is left untouched, because
    /// forcing `type: "object"` here would corrupt primitive parameter types
    /// that happen to flow through this path.
    #[test]
    fn non_object_schema_is_not_mutated() {
        let result = build_gemini_function_declaration("bare", None, json!({ "type": "string" }));

        assert_eq!(result["parameters"]["type"], "string");
        assert!(result["parameters"].get("properties").is_none());
    }

    fn routes_to_json_schema(schema: Value) -> bool {
        matches!(
            build_gemini_function_parameters(schema),
            GeminiFunctionParameters::JsonSchema(_)
        )
    }

    fn object_with_property(property: Value) -> Value {
        json!({
            "type": "object",
            "properties": { "value": property }
        })
    }

    #[test]
    fn integer_enum_uses_parameters_json_schema() {
        assert!(routes_to_json_schema(object_with_property(
            json!({ "type": "integer", "enum": [1, 2, 3] })
        )));
        // A string-valued enum on a non-string type is rejected as well.
        assert!(routes_to_json_schema(object_with_property(
            json!({ "type": "integer", "enum": ["1", "2"] })
        )));
        // Mixed members without a type.
        assert!(routes_to_json_schema(object_with_property(
            json!({ "enum": ["a", 1] })
        )));
        // A malformed (non-array) enum.
        assert!(routes_to_json_schema(object_with_property(
            json!({ "type": "string", "enum": "a" })
        )));
    }

    #[test]
    fn nullable_enum_with_null_uses_parameters_json_schema() {
        assert!(routes_to_json_schema(object_with_property(
            json!({ "enum": ["fast", "slow", null] })
        )));
        assert!(routes_to_json_schema(object_with_property(
            json!({ "anyOf": [{ "type": "string", "enum": ["a", "b"] }, { "enum": [null] }] })
        )));
    }

    #[test]
    fn string_enum_stays_on_parameters() {
        let schema = object_with_property(json!({ "type": "string", "enum": ["fast", "slow"] }));
        let result = build_gemini_function_declaration("mode", None, schema);

        assert!(result.get("parametersJsonSchema").is_none());
        assert_eq!(
            result["parameters"]["properties"]["value"]["enum"],
            json!(["fast", "slow"])
        );
        // A type-less string enum also stays.
        assert!(!routes_to_json_schema(object_with_property(
            json!({ "enum": ["a", "b"] })
        )));
    }

    #[test]
    fn unsupported_string_format_uses_parameters_json_schema() {
        for format in ["uri", "email", "uuid", "date"] {
            assert!(
                routes_to_json_schema(object_with_property(
                    json!({ "type": "string", "format": format })
                )),
                "{format}"
            );
        }
        // A documented format on the wrong type, or without a type.
        assert!(routes_to_json_schema(object_with_property(
            json!({ "type": "string", "format": "int64" })
        )));
        assert!(routes_to_json_schema(object_with_property(
            json!({ "format": "date-time" })
        )));
    }

    #[test]
    fn date_time_format_stays_on_parameters() {
        for property in [
            json!({ "type": "string", "format": "date-time" }),
            json!({ "type": "string", "format": "enum", "enum": ["a"] }),
            json!({ "type": "integer", "format": "int32" }),
            json!({ "type": "integer", "format": "int64" }),
            json!({ "type": "number", "format": "float" }),
            json!({ "type": "number", "format": "double" }),
        ] {
            let result = build_gemini_function_declaration(
                "when",
                None,
                object_with_property(property.clone()),
            );
            assert!(result.get("parametersJsonSchema").is_none(), "{property}");
            assert_eq!(
                result["parameters"]["properties"]["value"]["format"],
                property["format"]
            );
        }
    }

    #[test]
    fn boolean_property_schema_uses_parameters_json_schema() {
        assert!(routes_to_json_schema(json!({
            "type": "object",
            "properties": { "x": true, "y": { "type": "string" } }
        })));
        assert!(routes_to_json_schema(json!({
            "type": "object",
            "properties": { "x": false }
        })));
    }

    #[test]
    fn boolean_any_of_entry_uses_parameters_json_schema() {
        assert!(routes_to_json_schema(object_with_property(json!({
            "anyOf": [true, { "type": "string" }]
        }))));
        // A plain object-only anyOf stays on `parameters`.
        assert!(!routes_to_json_schema(object_with_property(json!({
            "anyOf": [{ "type": "string" }, { "type": "integer" }]
        }))));
    }
}
