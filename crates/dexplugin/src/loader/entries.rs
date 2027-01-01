//! The entries of a setting that is a list, changed one at a time.

use super::PluginLoader;
use crate::settings::validate_against_schema;
use dexcore::{DexError, DexResult};
use serde_json::{Map, Value};

impl PluginLoader {
    /// Add an entry to a list setting, each of its fields as `name=value`.
    pub fn add_setting_entry(&self, name: &str, key: &str, parts: &[String]) -> DexResult<()> {
        let (property, mut entries) = self.list_setting(name, key)?;
        entries.push(entry_of(&property["items"], key, parts)?);
        self.set_setting(name, key, Value::Array(entries))
    }

    /// Remove an entry of a list setting, counted from 1.
    pub fn remove_setting_entry(&self, name: &str, key: &str, number: usize) -> DexResult<()> {
        let (_, mut entries) = self.list_setting(name, key)?;
        if number == 0 || number > entries.len() {
            return Err(DexError::plugin(format!(
                "'{key}' has no entry {number}: it has {}",
                entries.len()
            )));
        }
        entries.remove(number - 1);
        self.set_setting(name, key, Value::Array(entries))
    }

    /// How a list setting is declared, and the entries it has now.
    fn list_setting(&self, name: &str, key: &str) -> DexResult<(Value, Vec<Value>)> {
        let manifest = self.get(name).ok_or_else(|| DexError::PluginNotFound {
            name: name.to_string(),
        })?;
        let property = manifest
            .settings_schema
            .as_ref()
            .and_then(|schema| schema["properties"].get(key))
            .filter(|property| property["items"]["properties"].is_object())
            .ok_or_else(|| {
                DexError::plugin(format!("Plugin '{name}' has no list setting '{key}'"))
            })?;
        let values = self.current_settings(&manifest);
        // Stored entries that no longer fit are passed over in `values`, and
        // writing on top of that would lose them.
        let stored = self.settings.read().get(name);
        let stored = stored.as_ref().and_then(|stored| stored.get(key));
        if stored.is_some_and(|stored| validate_against_schema(property, stored).is_err()) {
            return Err(DexError::plugin(format!(
                "The stored entries of '{key}' no longer fit the plugin; \
                 `plugin set` replaces them all"
            )));
        }
        let entries = values[key].as_array().cloned().unwrap_or_default();
        Ok((property.clone(), entries))
    }
}

/// An entry of the list `key`, whose shape is `items`, from `name=value` texts.
fn entry_of(items: &Value, key: &str, parts: &[String]) -> DexResult<Value> {
    let refuse = |why: String| DexError::plugin(format!("Setting '{key}': {why}"));
    let mut entry = Map::new();
    for part in parts {
        let (name, text) = part
            .split_once('=')
            .ok_or_else(|| refuse(format!("'{part}' is not a field as name=value")))?;
        let field = items["properties"]
            .get(name)
            .ok_or_else(|| refuse(format!("its entries have no field '{name}'")))?;
        let value = match field["type"].as_str() {
            Some("string") => Value::String(text.to_string()),
            _ => serde_json::from_str(text)
                .map_err(|_| refuse(format!("'{text}' is not a value of the field '{name}'")))?,
        };
        if entry.insert(name.to_string(), value).is_some() {
            return Err(refuse(format!("the field '{name}' is given twice")));
        }
    }
    let entry = Value::Object(entry);
    validate_against_schema(items, &entry).map_err(|e| refuse(e.to_string()))?;
    Ok(entry)
}
