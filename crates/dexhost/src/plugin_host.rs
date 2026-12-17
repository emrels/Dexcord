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
    instances: parking_lot::RwLock<Vec<dexplugin::runtime::PluginInstance>>,
}

impl PluginHost {
    /// Create a new plugin host.
    pub fn new(gpui_bindings: Option<Arc<GpuiBindings>>) -> DexResult<Self> {
        // Native layer enables ui/native capabilities
        let native_enabled = gpui_bindings.is_some();
        let runtime = PluginRuntime::with_options(dexplugin::runtime::RuntimeOptions {
            native_enabled,
            ..Default::default()
        })?;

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
            instances: parking_lot::RwLock::new(Vec::new()),
        })
    }

    /// Load and instantiate all enabled plugins.
    pub async fn load_plugins(&self) -> DexResult<()> {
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

            // Load plugin WASM bytes
            let loaded = match self.loader.get_loaded(&manifest.name) {
                Some(l) => l,
                None => {
                    warn!("Plugin '{}' has no WASM component, skipping", manifest.name);
                    continue;
                }
            };

            // Instantiate plugin
            match self.runtime.instantiate(&loaded).await {
                Ok(instance) => {
                    info!("Plugin '{}' instantiated successfully", manifest.name);
                    self.instances.write().push(instance);
                }
                Err(e) => {
                    warn!("Failed to instantiate plugin '{}': {}", manifest.name, e);
                }
            }
        }

        Ok(())
    }

    /// Get the plugin runtime.
    pub fn runtime(&self) -> &PluginRuntime {
        &self.runtime
    }

    /// Get mutable access to plugin instances for event dispatch.
    pub fn instances(
        &self,
    ) -> parking_lot::RwLockWriteGuard<'_, Vec<dexplugin::runtime::PluginInstance>> {
        self.instances.write()
    }
}
