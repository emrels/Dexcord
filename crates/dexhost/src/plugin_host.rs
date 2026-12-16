//! Plugin host for the injected DLL.

use dexcore::DexResult;
use dexnative::gpui::GpuiBindings;
use dexplugin::{loader::PluginLoader, runtime::PluginRuntime};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{info, warn};

/// Plugin host running inside Discord process.
pub struct PluginHost {
    runtime: PluginRuntime,
    loader: PluginLoader,
    gpui_bindings: Option<Arc<GpuiBindings>>,
}

impl PluginHost {
    /// Create a new plugin host.
    pub fn new(gpui_bindings: Option<Arc<GpuiBindings>>) -> DexResult<Self> {
        let runtime = PluginRuntime::new()?;

        let plugins_dir = dexcore::data_dir().join("plugins");
        let builtin_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("plugins")))
            .unwrap_or_else(|| PathBuf::from("plugins"));

        let loader = PluginLoader::new(plugins_dir, builtin_dir, false)?;

        Ok(Self {
            runtime,
            loader,
            gpui_bindings,
        })
    }

    /// Load all plugins.
    pub fn load_plugins(&self) -> DexResult<()> {
        let manifests = self.loader.load_all()?;
        info!("Loaded {} plugin manifests", manifests.len());

        for manifest in manifests {
            if !self.loader.is_enabled(&manifest.name) {
                info!("Plugin '{}' is disabled, skipping", manifest.name);
                continue;
            }

            // Check capability availability
            let native_available = self.gpui_bindings.is_some();
            let cap_set = dexplugin::capability::CapabilitySet::from_iter(
                manifest.capabilities.iter().copied(),
            );
            if let Err(e) = cap_set.check_availability(native_available) {
                warn!(
                    "Plugin '{}' requires unavailable capabilities: {}",
                    manifest.name, e
                );
                continue;
            }

            // Load plugin WASM
            if let Some(_loaded) = self.loader.get_loaded(&manifest.name) {
                // TODO: Instantiate and run plugin
                info!(
                    "Plugin '{}' loaded (instantiation not yet implemented)",
                    manifest.name
                );
            }
        }

        Ok(())
    }

    /// Get the plugin runtime.
    pub fn runtime(&self) -> &PluginRuntime {
        &self.runtime
    }
}
