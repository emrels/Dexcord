//! Dexcord plugin API, loader, and capability system.

pub mod api;
pub mod capability;
pub mod directory;
pub mod fields;
pub mod grant;
pub mod history;
pub mod loader;
pub mod manifest;
pub mod order;
pub mod package;
pub mod permission;
pub mod record;
pub mod runtime;
mod script;
pub mod settings;
pub mod storage;
pub mod usage;

use crate::loader::PluginLoader;
use crate::manifest::PluginManifest;
use dexcore::{DexConfig, DexResult};
use std::path::PathBuf;

/// High-level plugin manager.
pub struct PluginManager {
    loader: PluginLoader,
    _config: DexConfig,
}

impl PluginManager {
    /// Create a new plugin manager.
    pub fn new(config: DexConfig) -> DexResult<Self> {
        let plugins_dir = config
            .plugins
            .plugins_dir
            .clone()
            .unwrap_or_else(|| dexcore::data_dir().join("plugins"));

        let builtin_dir = config
            .plugins
            .builtin_plugins_dir
            .clone()
            .unwrap_or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|p| p.join("plugins")))
                    .unwrap_or_else(|| PathBuf::from("plugins"))
            });

        let loader = PluginLoader::new(plugins_dir, builtin_dir, config.plugins.allow_unsigned)?;

        Ok(Self {
            loader,
            _config: config,
        })
    }

    /// Load all enabled plugins.
    pub fn load_all(&mut self) -> DexResult<Vec<PluginManifest>> {
        self.loader.load_all()
    }

    /// Enable a plugin.
    pub fn enable(&mut self, name: &str) -> DexResult<()> {
        self.loader.enable(name)
    }

    /// Disable a plugin.
    pub fn disable(&mut self, name: &str) -> DexResult<()> {
        self.loader.disable(name)
    }

    /// Get loaded plugin manifests.
    pub fn plugins(&self) -> Vec<PluginManifest> {
        self.loader.plugins()
    }

    /// Get a plugin manifest by name.
    pub fn get(&self, name: &str) -> Option<PluginManifest> {
        self.loader.get(name)
    }
}

/// Load all plugins from a directory (standalone function for CLI use).
pub use crate::manifest::{load_plugins_from_dir, resolve_code_path, LoadedPlugin};
