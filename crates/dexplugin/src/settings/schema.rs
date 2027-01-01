//! The subset of JSON Schema that settings are declared in.

use dexcore::{DexError, DexResult};
use serde_json::Value;

/// Validate a JSON value against the supported subset of JSON Schema used by
/// plugin `settings_schema` declarations.
///
/// Supported keywords: `type`, `properties`, `required`, `additionalProperties`,
/// `items`, `enum`, `minimum`, `maximum`, `minLength`, `maxLength`, `maxItems`.
pub fn validate_against_schema(schema: &Value, value: &Value) -> DexResult<()> {
    validate_schema_at(schema, value, "$")
}

fn validate_schema_at(schema: &Value, value: &Value, path: &str) -> DexResult<()> {
    let Some(schema_obj) = schema.as_object() else {
        return Ok(());
    };

    if let Some(enum_values) = schema_obj.get("enum").and_then(Value::as_array) {
        if !enum_values.iter().any(|candidate| candidate == value) {
            return Err(DexError::plugin(format!(
                "{path}: value {value} is not one of the allowed enum values"
            )));
        }
    }

    if let Some(expected) = schema_obj.get("type") {
        if !matches_type(expected, value) {
            return Err(DexError::plugin(format!(
                "{path}: expected type {}, found {}",
                describe_type(expected),
                describe_value_type(value)
            )));
        }
    }

    if let Some(object) = value.as_object() {
        if let Some(required) = schema_obj.get("required").and_then(Value::as_array) {
            for key in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(key) {
                    return Err(DexError::plugin(format!(
                        "{path}: missing required property '{key}'"
                    )));
                }
            }
        }

        let properties = schema_obj.get("properties").and_then(Value::as_object);
        if let Some(properties) = properties {
            for (key, property_value) in object {
                if let Some(property_schema) = properties.get(key) {
                    validate_schema_at(property_schema, property_value, &format!("{path}.{key}"))?;
                } else if schema_obj
                    .get("additionalProperties")
                    .and_then(Value::as_bool)
                    == Some(false)
                {
                    return Err(DexError::plugin(format!(
                        "{path}: unknown property '{key}'"
                    )));
                }
            }
        }
    }

    if let Some(items) = value.as_array() {
        if let Some(max) = schema_obj.get("maxItems").and_then(Value::as_u64) {
            if items.len() as u64 > max {
                return Err(DexError::plugin(format!("{path}: more than {max} entries")));
            }
        }
        if let Some(item_schema) = schema_obj.get("items") {
            for (index, item) in items.iter().enumerate() {
                validate_schema_at(item_schema, item, &format!("{path}[{index}]"))?;
            }
        }
    }

    if let Some(text) = value.as_str() {
        let len = text.chars().count() as u64;
        if let Some(min) = schema_obj.get("minLength").and_then(Value::as_u64) {
            if len < min {
                return Err(DexError::plugin(format!(
                    "{path}: string is shorter than {min} characters"
                )));
            }
        }
        if let Some(max) = schema_obj.get("maxLength").and_then(Value::as_u64) {
            if len > max {
                return Err(DexError::plugin(format!(
                    "{path}: string is longer than {max} characters"
                )));
            }
        }
    }

    if let Some(number) = value.as_f64() {
        if let Some(min) = schema_obj.get("minimum").and_then(Value::as_f64) {
            if number < min {
                return Err(DexError::plugin(format!(
                    "{path}: value {number} is below minimum {min}"
                )));
            }
        }
        if let Some(max) = schema_obj.get("maximum").and_then(Value::as_f64) {
            if number > max {
                return Err(DexError::plugin(format!(
                    "{path}: value {number} is above maximum {max}"
                )));
            }
        }
    }

    Ok(())
}

fn matches_type(expected: &Value, value: &Value) -> bool {
    match expected {
        Value::String(name) => matches_single_type(name, value),
        Value::Array(names) => names
            .iter()
            .filter_map(Value::as_str)
            .any(|name| matches_single_type(name, value)),
        _ => true,
    }
}

fn matches_single_type(name: &str, value: &Value) -> bool {
    match name {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        _ => true,
    }
}

fn describe_type(expected: &Value) -> String {
    match expected {
        Value::String(name) => name.clone(),
        Value::Array(names) => names
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" | "),
        other => other.to_string(),
    }
}

fn describe_value_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
