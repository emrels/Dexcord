//! Plugin settings management.

use crate::manifest::PluginManifest;
use dexcore::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

/// Settings for a single plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginSetting {
    pub plugin_name: String,
    pub values: Value,
    pub schema_version: u32,
}

/// Manages settings for all plugins.
pub struct PluginSettings {
    settings: HashMap<String, PluginSetting>,
    data_dir: PathBuf,
}

impl PluginSettings {
    pub fn new() -> Self {
        Self::with_dir(dexcore::data_dir().join("plugin-settings"))
    }

    /// Create settings store backed by a specific directory.
    pub fn with_dir(data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        std::fs::create_dir_all(&data_dir).ok();

        Self {
            settings: HashMap::new(),
            data_dir,
        }
    }

    /// Load settings for a plugin from disk.
    pub fn load(&mut self, manifest: &PluginManifest) -> DexResult<()> {
        let path = self.setting_path(&manifest.name);
        if path.exists() {
            let content = std::fs::read_to_string(&path)?;
            let mut setting: PluginSetting = serde_json::from_str(&content)?;
            let outdated = setting.schema_version < manifest.settings_version;
            if outdated {
                setting.values = upgrade_values(manifest, setting.values);
                setting.schema_version = manifest.settings_version;
            }
            // A script plugin's stored values are checked one by one where
            // they are used: an update that changes one setting's type must not
            // cost the user the others.
            if let Some(schema) = manifest
                .settings_schema
                .as_ref()
                .filter(|_| manifest.main.is_none())
            {
                validate_against_schema(schema, &setting.values).map_err(|e| {
                    DexError::plugin(format!(
                        "Invalid settings for plugin '{}': {e}",
                        manifest.name
                    ))
                })?;
            }
            self.settings.insert(manifest.name.clone(), setting);
            if outdated {
                // Keep the previous file so a bad upgrade can be undone by hand.
                std::fs::write(path.with_extension("json.bak"), content)?;
                self.save(&manifest.name)?;
            }
        } else if let Some(defaults) = &manifest.default_settings {
            if let Some(schema) = &manifest.settings_schema {
                validate_against_schema(schema, defaults).map_err(|e| {
                    DexError::plugin(format!(
                        "Invalid default settings for plugin '{}': {e}",
                        manifest.name
                    ))
                })?;
            }
            // Use defaults
            let setting = PluginSetting {
                plugin_name: manifest.name.clone(),
                values: defaults.clone(),
                schema_version: manifest.settings_version,
            };
            self.settings.insert(manifest.name.clone(), setting);
            self.save(&manifest.name)?;
        }
        Ok(())
    }

    /// Save settings for a plugin to disk.
    pub fn save(&self, plugin_name: &str) -> DexResult<()> {
        if let Some(setting) = self.settings.get(plugin_name) {
            let path = self.setting_path(plugin_name);
            let content = serde_json::to_string_pretty(setting)?;
            replace_file(&path, &content)?;
        }
        Ok(())
    }

    /// Get settings for a plugin.
    pub fn get(&self, plugin_name: &str) -> Option<Value> {
        self.settings.get(plugin_name).map(|s| s.values.clone())
    }

    /// Update settings for a plugin.
    pub fn set(&mut self, plugin_name: &str, values: Value) -> DexResult<()> {
        if let Some(setting) = self.settings.get_mut(plugin_name) {
            setting.values = values;
        } else {
            self.settings.insert(
                plugin_name.to_string(),
                PluginSetting {
                    plugin_name: plugin_name.to_string(),
                    values,
                    schema_version: 1,
                },
            );
        }
        self.save(plugin_name)
    }

    /// Forget what is held for a plugin, so that the next [`Self::load`] is the
    /// only source of its values.
    pub(crate) fn unload(&mut self, plugin_name: &str) {
        self.settings.remove(plugin_name);
    }

    /// Validate `values` against the plugin manifest schema, then store them.
    pub fn set_validated(&mut self, manifest: &PluginManifest, values: Value) -> DexResult<()> {
        if let Some(schema) = &manifest.settings_schema {
            validate_against_schema(schema, &values).map_err(|e| {
                DexError::plugin(format!(
                    "Invalid settings for plugin '{}': {e}",
                    manifest.name
                ))
            })?;
        }
        self.replace(manifest, values)
    }

    /// Store `values` for a plugin, which the caller has checked.
    pub(crate) fn replace(&mut self, manifest: &PluginManifest, values: Value) -> DexResult<()> {
        // A file that could not be loaded may hold hand edits; keep it.
        let path = self.setting_path(&manifest.name);
        if !self.settings.contains_key(&manifest.name) && path.exists() {
            std::fs::copy(&path, path.with_extension("json.bak"))?;
        }
        let setting = PluginSetting {
            plugin_name: manifest.name.clone(),
            values,
            schema_version: manifest.settings_version,
        };
        self.settings.insert(manifest.name.clone(), setting);
        self.save(&manifest.name)
    }

    /// Current settings schema version for a plugin.
    pub fn schema_version(&self, plugin_name: &str) -> Option<u32> {
        self.settings.get(plugin_name).map(|s| s.schema_version)
    }

    /// Migrate settings for a plugin (when schema changes).
    pub fn migrate(
        &mut self,
        plugin_name: &str,
        migrate_fn: impl FnOnce(Value) -> Value,
    ) -> DexResult<()> {
        if let Some(setting) = self.settings.get_mut(plugin_name) {
            setting.values = migrate_fn(setting.values.clone());
            setting.schema_version += 1;
            self.save(plugin_name)
        } else {
            Err(DexError::PluginNotFound {
                name: plugin_name.to_string(),
            })
        }
    }

    /// Migrate settings to a target schema version, idempotently.
    ///
    /// The migration runs only when the stored version is below `target_version`.
    pub fn migrate_to(
        &mut self,
        plugin_name: &str,
        target_version: u32,
        migrate_fn: impl FnOnce(Value) -> Value,
    ) -> DexResult<bool> {
        let Some(setting) = self.settings.get_mut(plugin_name) else {
            return Err(DexError::PluginNotFound {
                name: plugin_name.to_string(),
            });
        };

        if setting.schema_version >= target_version {
            return Ok(false);
        }

        setting.values = migrate_fn(setting.values.clone());
        setting.schema_version = target_version;
        self.save(plugin_name)?;
        Ok(true)
    }

    fn setting_path(&self, plugin_name: &str) -> PathBuf {
        self.data_dir.join(format!("{}.json", plugin_name))
    }
}

/// Write `content` so that a reader sees the old file or the new one, never a
/// part of it.
pub(crate) fn replace_file(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    let partial = path.with_extension("tmp");
    std::fs::write(&partial, content)?;
    std::fs::rename(partial, path)
}

/// Carry stored settings over to the manifest's current layout: stored values
/// win, new defaults are added, and keys a closed schema no longer declares are
/// dropped.
fn upgrade_values(manifest: &PluginManifest, mut values: Value) -> Value {
    let Some(object) = values.as_object_mut() else {
        return values;
    };

    if let Some(schema) = &manifest.settings_schema {
        if schema.get("additionalProperties").and_then(Value::as_bool) == Some(false) {
            let properties = schema.get("properties").and_then(Value::as_object);
            object.retain(|key, _| properties.is_some_and(|known| known.contains_key(key)));
        }
    }

    if let Some(defaults) = manifest
        .default_settings
        .as_ref()
        .and_then(Value::as_object)
    {
        for (key, default) in defaults {
            object.entry(key.clone()).or_insert_with(|| default.clone());
        }
    }

    values
}

/// Validate a JSON value against the supported subset of JSON Schema used by
/// plugin `settings_schema` declarations.
///
/// Supported keywords: `type`, `properties`, `required`, `additionalProperties`,
/// `items`, `enum`, `minimum`, `maximum`, `minLength`, `maxLength`.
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

impl Default for PluginSettings {
    fn default() -> Self {
        Self::new()
    }
}
