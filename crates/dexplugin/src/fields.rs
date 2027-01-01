//! A plugin's settings as a list of controls, and as the strings it reads.

use crate::manifest::PluginManifest;
use crate::settings::validate_against_schema;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// What a setting can be changed to.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldKind {
    Toggle(bool),
    /// One of the schema's `enum` values.
    Choice {
        options: Vec<Value>,
        selected: usize,
    },
    /// An integer with both a `minimum` and a `maximum`.
    Number {
        value: i64,
        min: i64,
        max: i64,
    },
    /// A list of entries with named fields.
    List(Vec<Value>),
    /// Anything else; it cannot be changed in the menu.
    Fixed(String),
}

/// One property declared by a plugin's settings schema.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingField {
    pub key: String,
    /// The property's `title`, or its key.
    pub label: String,
    pub kind: FieldKind,
}

/// The values in effect: the schema's property defaults, overridden by the
/// manifest's `default_settings`, overridden by what is stored. A stored value
/// that is not of its setting's type does not count.
pub fn effective_values(manifest: &PluginManifest, stored: Option<Value>) -> Value {
    let mut values = Map::new();
    for (key, property) in properties(manifest).into_iter().flatten() {
        if let Some(default) = property.get("default") {
            values.insert(key.clone(), default.clone());
        }
    }
    for layer in [manifest.default_settings.clone(), stored] {
        if let Some(Value::Object(layer)) = layer {
            let usable = |(key, value): &(String, Value)| {
                properties(manifest)
                    .and_then(|declared| declared.get(key))
                    .is_none_or(|property| validate_against_schema(property, value).is_ok())
            };
            values.extend(layer.into_iter().filter(usable));
        }
    }
    Value::Object(values)
}

/// The values as a plugin reads them: strings as they are, everything else as
/// JSON.
pub fn runtime_values(values: &Value) -> HashMap<String, String> {
    values
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), plain(value)))
        .collect()
}

/// A control for every property of the schema, ordered by key.
pub fn setting_fields(manifest: &PluginManifest, values: &Value) -> Vec<SettingField> {
    let mut fields: Vec<SettingField> = properties(manifest)
        .into_iter()
        .flatten()
        .map(|(key, property)| SettingField {
            key: key.clone(),
            label: property
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(key)
                .to_string(),
            kind: kind_of(property, values.get(key)),
        })
        .collect();
    fields.sort_by(|a, b| a.key.cmp(&b.key));
    fields
}

fn properties(manifest: &PluginManifest) -> Option<&Map<String, Value>> {
    manifest
        .settings_schema
        .as_ref()?
        .get("properties")?
        .as_object()
}

fn kind_of(property: &Value, value: Option<&Value>) -> FieldKind {
    if let Some(options) = property.get("enum").and_then(Value::as_array) {
        if !options.is_empty() {
            let selected = options.iter().position(|option| Some(option) == value);
            return FieldKind::Choice {
                options: options.clone(),
                selected: selected.unwrap_or(0),
            };
        }
    }
    let bound = |name: &str| property.get(name).and_then(Value::as_i64);
    match property.get("type").and_then(Value::as_str) {
        Some("boolean") => FieldKind::Toggle(value.and_then(Value::as_bool).unwrap_or(false)),
        Some("integer") => match (bound("minimum"), bound("maximum")) {
            (Some(min), Some(max)) if min <= max => FieldKind::Number {
                value: value.and_then(Value::as_i64).unwrap_or(min).clamp(min, max),
                min,
                max,
            },
            _ => fixed(value),
        },
        Some("array") if property["items"]["properties"].is_object() => {
            let entries = value.and_then(Value::as_array);
            FieldKind::List(entries.cloned().unwrap_or_default())
        }
        _ => fixed(value),
    }
}

fn fixed(value: Option<&Value>) -> FieldKind {
    FieldKind::Fixed(value.map(plain).unwrap_or_default())
}

/// A value without the quotes JSON puts around strings.
pub fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}
