//! Plugin settings management.

mod schema;
mod typed;

use crate::manifest::PluginManifest;
use dexcore::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

pub use schema::validate_against_schema;
pub(crate) use typed::typed_settings;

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

impl Default for PluginSettings {
    fn default() -> Self {
        Self::new()
    }
}
