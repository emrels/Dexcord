//! Plugin loader and discovery.

mod consent;
mod order;

use crate::fields::{effective_values, runtime_values, setting_fields, SettingField};
use crate::grant::Grants;
use crate::manifest::{resolve_code_path, LoadedPlugin, PluginManifest};
use crate::order::Order;
use crate::runtime::WIT_VERSION;
use crate::settings::{replace_file, validate_against_schema, PluginSettings};
use dexcore::{DexError, DexResult};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

/// File that persists the user's enable/disable choices.
const STATE_FILE: &str = "plugin-state.json";

/// Plugin loader handles discovery, loading, and management of plugins.
pub struct PluginLoader {
    plugins_dir: PathBuf,
    builtin_dir: PathBuf,
    _allow_unsigned: bool,
    plugins: RwLock<HashMap<String, LoadedPlugin>>,
    states: RwLock<HashMap<String, bool>>,
    state_path: PathBuf,
    grants: Grants,
    order: Order,
    settings: Arc<RwLock<PluginSettings>>,
}

impl PluginLoader {
    /// Create a new plugin loader.
    pub fn new(
        plugins_dir: PathBuf,
        builtin_dir: PathBuf,
        allow_unsigned: bool,
    ) -> DexResult<Self> {
        std::fs::create_dir_all(&plugins_dir)?;
        std::fs::create_dir_all(&builtin_dir)?;

        let state_path = plugins_dir.join(STATE_FILE);
        let states = load_states(&state_path)?;
        let settings = Arc::new(RwLock::new(PluginSettings::new()));
        let grants = Grants::new(&plugins_dir);
        let order = Order::new(&plugins_dir);

        Ok(Self {
            plugins_dir,
            builtin_dir,
            _allow_unsigned: allow_unsigned,
            plugins: RwLock::new(HashMap::new()),
            states: RwLock::new(states),
            state_path,
            grants,
            order,
            settings,
        })
    }

    /// Keep plugin settings in `dir` instead of the default data directory.
    /// Call before loading plugins.
    pub fn with_settings_dir(mut self, dir: PathBuf) -> Self {
        self.settings = Arc::new(RwLock::new(PluginSettings::with_dir(dir)));
        self
    }

    /// Load all plugins from both directories.
    pub fn load_all(&self) -> DexResult<Vec<PluginManifest>> {
        let mut manifests = Vec::new();

        // Load built-in plugins first
        manifests.extend(self.load_from_dir(&self.builtin_dir, true)?);

        // Load user plugins
        manifests.extend(self.load_from_dir(&self.plugins_dir, false)?);

        Ok(manifests)
    }

    /// Load plugins from a specific directory.
    fn load_from_dir(&self, dir: &Path, _is_builtin: bool) -> DexResult<Vec<PluginManifest>> {
        let mut manifests = Vec::new();

        if !dir.exists() {
            return Ok(manifests);
        }

        // First pass: collect all valid manifests from this directory
        let mut loaded_this_dir = Vec::new();
        let mut names_seen = std::collections::HashSet::new();
        let mut has_duplicates = false;

        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();

            if !path.is_dir() {
                continue;
            }

            match PluginManifest::load_from_dir(&path) {
                Ok(manifest) => {
                    if let Err(e) = manifest.validate() {
                        tracing::warn!("Invalid plugin manifest in {}: {e}", path.display());
                        continue;
                    }
                    if !manifest.is_compatible(WIT_VERSION) {
                        tracing::warn!(
                            "Plugin {} needs another API version than {}, or a newer Dexcord",
                            manifest.name,
                            WIT_VERSION
                        );
                        continue;
                    }
                    let code_path = match resolve_code_path(&path, &manifest) {
                        Some(p) => p,
                        None => {
                            tracing::warn!(
                                "No code found for plugin {} in {}",
                                manifest.name,
                                path.display()
                            );
                            continue;
                        }
                    };
                    if !names_seen.insert(manifest.name.clone()) {
                        tracing::warn!(
                            "Duplicate plugin name '{}' in {}",
                            manifest.name,
                            dir.display()
                        );
                        has_duplicates = true;
                    }
                    loaded_this_dir.push((manifest, path, code_path));
                }
                Err(e) => {
                    tracing::warn!(
                        "Failed to load plugin manifest from {}: {}",
                        path.display(),
                        e
                    );
                }
            }
        }

        // If we found duplicates, reject all plugins with those names
        if has_duplicates {
            let mut name_counts = std::collections::HashMap::new();
            for (manifest, _, _) in &loaded_this_dir {
                *name_counts.entry(manifest.name.clone()).or_insert(0) += 1;
            }
            let duplicate_names: std::collections::HashSet<_> = name_counts
                .into_iter()
                .filter(|(_, count)| *count > 1)
                .map(|(name, _)| name)
                .collect();

            loaded_this_dir.retain(|(manifest, _, _)| !duplicate_names.contains(&manifest.name));

            for name in &duplicate_names {
                tracing::warn!("Rejecting all plugins named '{}' due to duplicates", name);
            }
        }

        // Second pass: load WASM and register
        for (manifest, path, code_path) in loaded_this_dir {
            let code = match std::fs::read(&code_path) {
                Ok(bytes) => bytes,
                Err(e) => {
                    tracing::warn!("Failed to read plugin {}: {}", manifest.name, e);
                    continue;
                }
            };

            let modules = match crate::package::modules(&path, &manifest) {
                Ok(modules) => modules,
                Err(e) => {
                    tracing::warn!("Failed to read plugin {}: {}", manifest.name, e);
                    continue;
                }
            };

            let enabled = self
                .states
                .read()
                .get(&manifest.name)
                .copied()
                .unwrap_or(manifest.enabled_by_default);

            let loaded = LoadedPlugin {
                manifest: manifest.clone(),
                path,
                code,
                modules,
                enabled,
                instance_id: Uuid::new_v4(),
            };

            let mut plugins = self.plugins.write();
            if plugins.contains_key(&manifest.name) {
                // Should not happen since we deduped, but guard anyway
                tracing::warn!(
                    "Duplicate plugin name '{}' across directories, skipping",
                    manifest.name
                );
                continue;
            }
            plugins.insert(manifest.name.clone(), loaded);

            // Load settings
            if let Err(e) = self.settings.write().load(&manifest) {
                tracing::warn!(
                    "Failed to load settings for plugin {}: {}",
                    manifest.name,
                    e
                );
            }

            manifests.push(manifest);
        }

        Ok(manifests)
    }

    /// Enable a plugin and persist the choice.
    pub fn enable(&self, name: &str) -> DexResult<()> {
        self.set_enabled(name, true)
    }

    /// Disable a plugin and persist the choice.
    pub fn disable(&self, name: &str) -> DexResult<()> {
        self.set_enabled(name, false)
    }

    fn set_enabled(&self, name: &str, enabled: bool) -> DexResult<()> {
        if enabled && self.get(name).is_some() && self.accepted(name).is_none() {
            return Err(DexError::plugin(format!(
                "Plugin '{name}' is not accepted yet: dexcli plugin accept {name}"
            )));
        }
        {
            let mut plugins = self.plugins.write();
            let plugin = plugins
                .get_mut(name)
                .ok_or_else(|| DexError::PluginNotFound {
                    name: name.to_string(),
                })?;
            plugin.enabled = enabled;
        }

        self.store_state(name, enabled)
    }

    /// Get all loaded plugin manifests.
    pub fn plugins(&self) -> Vec<PluginManifest> {
        self.plugins
            .read()
            .values()
            .map(|p| p.manifest.clone())
            .collect()
    }

    /// Get a plugin manifest by name.
    pub fn get(&self, name: &str) -> Option<PluginManifest> {
        self.plugins.read().get(name).map(|p| p.manifest.clone())
    }

    /// Get loaded plugin with WASM bytes.
    pub fn get_loaded(&self, name: &str) -> Option<LoadedPlugin> {
        self.plugins.read().get(name).cloned()
    }

    /// Whether the plugin is switched on and accepted.
    pub fn is_enabled(&self, name: &str) -> bool {
        self.runnable(name).is_some()
    }

    /// The settings in effect for a plugin, read afresh from its file.
    fn current_settings(&self, manifest: &PluginManifest) -> serde_json::Value {
        let mut settings = self.settings.write();
        settings.unload(&manifest.name);
        if let Err(e) = settings.load(manifest) {
            tracing::warn!("Using default settings for plugin {}: {}", manifest.name, e);
        }
        effective_values(manifest, settings.get(&manifest.name))
    }

    /// A plugin's settings as it reads them.
    pub fn runtime_settings(&self, name: &str) -> HashMap<String, String> {
        self.get(name)
            .map(|manifest| runtime_values(&self.current_settings(&manifest)))
            .unwrap_or_default()
    }

    /// A plugin's settings as controls.
    pub fn setting_fields(&self, name: &str) -> Vec<SettingField> {
        self.get(name)
            .map(|manifest| setting_fields(&manifest, &self.current_settings(&manifest)))
            .unwrap_or_default()
    }

    /// Change one setting and persist it, if the schema allows the value.
    pub fn set_setting(&self, name: &str, key: &str, value: serde_json::Value) -> DexResult<()> {
        let manifest = self.get(name).ok_or_else(|| DexError::PluginNotFound {
            name: name.to_string(),
        })?;
        let mut values = self.current_settings(&manifest);
        if let Some(object) = values.as_object_mut() {
            object.insert(key.to_string(), value.clone());
        }
        if let Some(schema) = &manifest.settings_schema {
            validate_against_schema(schema, &values)?;
        }
        // Only what was stored and what changed is written, so that other
        // properties keep following the plugin's defaults.
        let mut settings = self.settings.write();
        let mut stored = settings.get(name).unwrap_or_else(|| serde_json::json!({}));
        if let Some(object) = stored.as_object_mut() {
            object.insert(key.to_string(), value);
        }
        settings.replace(&manifest, stored)
    }

    /// [`Self::set_setting`] with the value as the user typed it: as it is for
    /// a string setting, and as JSON for every other kind.
    pub fn set_setting_text(&self, name: &str, key: &str, text: &str) -> DexResult<()> {
        let manifest = self.get(name).ok_or_else(|| DexError::PluginNotFound {
            name: name.to_string(),
        })?;
        let property = manifest
            .settings_schema
            .as_ref()
            .and_then(|schema| schema["properties"].get(key))
            .ok_or_else(|| DexError::plugin(format!("Plugin '{name}' has no setting '{key}'")))?;
        let value = match property["type"].as_str() {
            Some("string") => serde_json::Value::String(text.to_string()),
            _ => serde_json::from_str(text).map_err(|_| {
                DexError::plugin(format!("'{text}' is not a value of the setting '{key}'"))
            })?,
        };
        self.set_setting(name, key, value)
    }

    /// Get plugin settings manager.
    pub fn settings(&self) -> Arc<RwLock<PluginSettings>> {
        self.settings.clone()
    }

    /// Directory where user plugins are installed.
    pub fn plugins_dir(&self) -> &Path {
        &self.plugins_dir
    }
}

fn load_states(path: &Path) -> DexResult<HashMap<String, bool>> {
    if !path.exists() {
        return Ok(HashMap::new());
    }

    let content = std::fs::read_to_string(path)?;
    match serde_json::from_str(&content) {
        Ok(states) => Ok(states),
        Err(e) => {
            tracing::warn!(
                path = %path.display(),
                "Ignoring corrupt plugin state file: {e}"
            );
            Ok(HashMap::new())
        }
    }
}

fn save_states(path: &Path, states: &HashMap<String, bool>) -> DexResult<()> {
    let content = serde_json::to_string_pretty(states)?;
    replace_file(path, &content)?;
    Ok(())
}
