//! Plugin manifest and metadata.

use crate::capability::Capability;
use dexcore::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Plugin manifest (dexcord-plugin.toml).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    /// Plugin name (unique identifier)
    pub name: String,

    /// Semantic version
    pub version: String,

    /// Human-readable description
    pub description: String,

    /// Author name
    pub author: Option<String>,

    /// Repository URL
    pub repository: Option<String>,

    /// Required capabilities
    #[serde(default)]
    pub capabilities: Vec<Capability>,

    /// Entry point function (WASM export name)
    #[serde(default = "default_entry")]
    pub entry: String,

    /// Explicit component file name inside the plugin directory.
    ///
    /// When omitted the loader tries `plugin.wasm`, `<name>.wasm`, and
    /// `<name_with_underscores>.wasm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm_file: Option<String>,

    /// Minimum Dexcord API version
    #[serde(default = "default_api_version")]
    pub min_api_version: String,

    /// Maximum Dexcord API version (exclusive)
    pub max_api_version: Option<String>,

    /// Plugin-specific settings schema (JSON Schema)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings_schema: Option<serde_json::Value>,

    /// Version of the settings layout. Raise it when stored settings must be
    /// migrated to match a new schema.
    #[serde(default = "default_settings_version")]
    pub settings_version: u32,

    /// Default settings values
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_settings: Option<serde_json::Value>,

    /// Whether plugin is enabled by default
    #[serde(default = "default_true")]
    pub enabled_by_default: bool,
}

fn default_true() -> bool {
    true
}

fn default_settings_version() -> u32 {
    1
}

fn default_entry() -> String {
    "init".to_string()
}

fn default_api_version() -> String {
    "0.1.0".to_string()
}

/// Loaded plugin with metadata.
#[derive(Debug, Clone)]
pub struct LoadedPlugin {
    pub manifest: PluginManifest,
    pub path: PathBuf,
    pub wasm_bytes: Vec<u8>,
    pub enabled: bool,
    pub instance_id: Uuid,
}

impl PluginManifest {
    /// Load manifest from a directory (reads dexcord-plugin.toml).
    pub fn load_from_dir(dir: &std::path::Path) -> DexResult<Self> {
        let manifest_path = dir.join("dexcord-plugin.toml");
        if !manifest_path.exists() {
            return Err(DexError::Plugin {
                message: format!("Manifest not found: {}", manifest_path.display()),
            });
        }

        let content = std::fs::read_to_string(&manifest_path)?;
        let manifest: PluginManifest = toml::from_str(&content)?;
        Ok(manifest)
    }

    /// Validate manifest.
    pub fn validate(&self) -> DexResult<()> {
        if self.name.is_empty() {
            return Err(DexError::Plugin {
                message: "Plugin name cannot be empty".to_string(),
            });
        }

        if self.version.is_empty() {
            return Err(DexError::Plugin {
                message: "Plugin version cannot be empty".to_string(),
            });
        }

        if self.entry.is_empty() {
            return Err(DexError::Plugin {
                message: "Plugin entry point cannot be empty".to_string(),
            });
        }

        // Validate semantic versions up front so compatibility checks are meaningful.
        if let Err(e) = semver::Version::parse(&self.version) {
            return Err(DexError::Plugin {
                message: format!("Plugin version '{}' is not valid semver: {e}", self.version),
            });
        }
        if let Err(e) = semver::Version::parse(&self.min_api_version) {
            return Err(DexError::Plugin {
                message: format!(
                    "min_api_version '{}' is not valid semver: {e}",
                    self.min_api_version
                ),
            });
        }
        if let Some(max) = &self.max_api_version {
            if let Err(e) = semver::Version::parse(max) {
                return Err(DexError::Plugin {
                    message: format!("max_api_version '{max}' is not valid semver: {e}"),
                });
            }
        }

        // Validate capabilities
        for cap in &self.capabilities {
            let _ = cap.description(); // Just to check it's valid
        }

        Ok(())
    }

    /// Resolve the component export name from the manifest entry.
    ///
    /// Manifests may use a namespaced form (`dexcord_logger::init`) while the
    /// component export is the final segment (`init`).
    pub fn entry_function(&self) -> &str {
        self.entry
            .rsplit("::")
            .next()
            .filter(|segment| !segment.is_empty())
            .unwrap_or("init")
    }

    /// Check if plugin is compatible with current API version.
    pub fn is_compatible(&self, api_version: &str) -> bool {
        let (Ok(api), Ok(min)) = (
            semver::Version::parse(api_version),
            semver::Version::parse(&self.min_api_version),
        ) else {
            return false;
        };

        if api < min {
            return false;
        }

        match &self.max_api_version {
            Some(max) => semver::Version::parse(max)
                .map(|max| api < max)
                .unwrap_or(false),
            None => true,
        }
    }
}

/// Load all valid plugins from a directory.
///
/// Scans the directory for subdirectories containing `dexcord-plugin.toml`,
/// validates them, reads the WASM component file, and returns a list of
/// `LoadedPlugin` instances ready for instantiation.
///
/// Plugins that fail validation, have missing WASM files, or are incompatible
/// with the current WIT version are skipped with a warning log.
pub fn load_plugins_from_dir(dir: &Path) -> DexResult<Vec<LoadedPlugin>> {
    let mut loaded_plugins = Vec::new();

    if !dir.exists() {
        return Ok(loaded_plugins);
    }

    use crate::runtime::WIT_VERSION;

    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();

        if !path.is_dir() {
            continue;
        }

        match PluginManifest::load_from_dir(&path) {
            Ok(manifest) => {
                if !manifest.validate().is_ok() {
                    tracing::warn!(
                        "Invalid plugin manifest in {}: validation failed",
                        path.display()
                    );
                    continue;
                }
                if !manifest.is_compatible(WIT_VERSION) {
                    tracing::warn!(
                        "Plugin {} incompatible with API version {}",
                        manifest.name,
                        WIT_VERSION
                    );
                    continue;
                }
                let wasm_path = match resolve_wasm_path(&path, &manifest) {
                    Some(p) => p,
                    None => {
                        tracing::warn!(
                            "WASM file not found for plugin {} in {}",
                            manifest.name,
                            path.display()
                        );
                        continue;
                    }
                };

                let wasm_bytes = match std::fs::read(&wasm_path) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        tracing::warn!("Failed to read WASM for plugin {}: {}", manifest.name, e);
                        continue;
                    }
                };

                let loaded = LoadedPlugin {
                    manifest,
                    path,
                    wasm_bytes,
                    enabled: true, // Default to enabled for direct loading
                    instance_id: Uuid::new_v4(),
                };

                loaded_plugins.push(loaded);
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

    Ok(loaded_plugins)
}

/// Resolve the component file for a plugin directory.
pub fn resolve_wasm_path(dir: &Path, manifest: &PluginManifest) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(name) = &manifest.wasm_file {
        candidates.push(dir.join(name));
    }
    candidates.push(dir.join("plugin.wasm"));
    candidates.push(dir.join(format!("{}.wasm", manifest.name)));
    let underscored = manifest.name.replace('-', "_");
    if underscored != manifest.name {
        candidates.push(dir.join(format!("{underscored}.wasm")));
    }

    candidates.into_iter().find(|path| path.is_file())
}
