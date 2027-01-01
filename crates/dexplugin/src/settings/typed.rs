//! Stored settings as the types a script plugin's manifest declares.

use super::validate_against_schema;
use crate::manifest::PluginManifest;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// The declared settings of a script plugin with the values in `stored`, which
/// holds them as text; one that is missing or not of its type has its default.
pub(crate) fn typed_settings(
    manifest: &PluginManifest,
    stored: &HashMap<String, String>,
) -> Map<String, Value> {
    let properties = manifest
        .settings_schema
        .as_ref()
        .and_then(|schema| schema["properties"].as_object());
    let value = |key: &str, property: &Value| {
        let stored = stored
            .get(key)
            .and_then(|text| match property["type"].as_str() {
                Some("string") => Some(json!(text)),
                _ => serde_json::from_str(text).ok(),
            });
        stored
            .filter(|value| validate_against_schema(property, value).is_ok())
            .unwrap_or_else(|| property["default"].clone())
    };
    properties
        .into_iter()
        .flatten()
        .map(|(key, property)| (key.clone(), value(key, property)))
        .collect()
}
