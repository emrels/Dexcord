//! Plugin runtime (WASM Component Model).
//!
//! Each plugin gets its own capability-limited [`Linker`], its own store with a
//! fuel budget, and its own settings/storage maps. Guest traps are reported as
//! [`DexError::Plugin`] and never unwind into the host process.

mod budget;
mod events;
mod host;
mod instance;
mod script_host;

pub use budget::{Budget, Ceilings};
pub use script_host::script_engine_path;

use crate::capability::{Capability, CapabilitySet};
use crate::directory::SharedDirectory;
use crate::manifest::{LoadedPlugin, PluginManifest};
use crate::script::Script;
pub use crate::script::{
    told_first, without_kept, Activity, ActivityKind, Blockable, Presence, PresenceChanges,
    SendAttachment, SendChanges, SendDraft, SendVerdict, Status,
};
use crate::settings::typed_settings;
use crate::storage::PluginStorages;
use dexcore::scene::Scene;
use dexcore::{DexError, DexResult};
pub use host::{
    HTTP_INTERFACE, LOG_INTERFACE, SETTINGS_INTERFACE, STORAGE_INTERFACE, TIMERS_INTERFACE,
    UI_INTERFACE, WEBSOCKET_INTERFACE,
};
pub use instance::PluginInstance;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use tracing::debug;
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store};

/// Version of the WIT contract shipped with this build.
pub const WIT_VERSION: &str = "0.1.0";

/// The WIT contract, embedded for documentation and tooling.
pub const WIT_CONTRACT: &str = include_str!("../wit/dexcord-plugin.wit");

/// Default fuel budget per plugin instance.
pub const DEFAULT_FUEL_LIMIT: u64 = 50_000_000;

/// The engine script plugins run in, looked for next to the running program.
pub const SCRIPT_ENGINE_FILE: &str = "dexjs.wasm";
/// Names another file for it, for tests and development.
pub const SCRIPT_ENGINE_VARIABLE: &str = "DEXCORD_JS_ENGINE";

/// Export names defined by the plugin world.
pub const GATEWAY_MESSAGE_EXPORT: &str = "on-gateway-message";
pub const UI_EVENT_EXPORT: &str = "on-ui-event";
pub const REST_REQUEST_EXPORT: &str = "on-rest-request";
pub const REST_RESPONSE_EXPORT: &str = "on-rest-response";

/// Runtime configuration shared by every plugin instance.
#[derive(Debug, Clone)]
pub struct RuntimeOptions {
    /// Whether the native layer is available (gates the `ui`/`native` capabilities).
    pub native_enabled: bool,
    /// Fuel budget granted to each plugin instance.
    pub fuel_limit: u64,
    /// Where script plugins keep what they store.
    pub storages: PluginStorages,
    /// What the server has told, shared with whoever feeds it.
    pub directory: SharedDirectory,
    /// For the author of a plugin, as `plugin check` is: why a script did not
    /// start is said in full, even where it could hold a stored message, and
    /// what it logs is kept for the caller instead of going to Dexcord's log.
    /// Only for a runtime that is given no message and whose storage starts
    /// empty.
    pub for_author: bool,
    /// What the plugins of this runtime, and of every other given the same
    /// one, may use together.
    pub budget: Budget,
}

impl Default for RuntimeOptions {
    fn default() -> Self {
        Self {
            native_enabled: false,
            fuel_limit: DEFAULT_FUEL_LIMIT,
            storages: PluginStorages::default(),
            directory: SharedDirectory::default(),
            for_author: false,
            budget: Budget::default(),
        }
    }
}

/// Plugin runtime (engine + per-plugin linker construction).
pub struct PluginRuntime {
    engine: Engine,
    options: RuntimeOptions,
}

/// A plugin's scene, shared with whoever shows it.
#[derive(Debug, Clone, Default)]
pub struct SharedScene(Arc<Mutex<Scene>>);

impl SharedScene {
    pub fn get(&self) -> Scene {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, scene: Scene) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = scene;
    }
}

/// Per-plugin state stored inside the Wasmtime store.
pub struct PluginState {
    pub manifest: PluginManifest,
    pub capabilities: CapabilitySet,
    pub settings: HashMap<String, String>,
    pub storage: HashMap<String, String>,
    /// What the plugin wants drawn.
    pub scene: SharedScene,
    /// Set for a script plugin.
    script: Option<Script>,
    for_author: bool,
    /// What the script logged, in a runtime for its author.
    kept_log: Vec<String>,
    limits: budget::Limits,
    budget: Budget,
}

impl PluginState {
    /// Snapshot plugin settings for host-side persistence.
    pub fn settings_snapshot(&self) -> HashMap<String, String> {
        self.settings.clone()
    }

    /// Snapshot plugin storage.
    pub fn storage_snapshot(&self) -> HashMap<String, String> {
        self.storage.clone()
    }
}

impl PluginRuntime {
    /// Create a runtime in safe mode (native capabilities disabled).
    pub fn new() -> DexResult<Self> {
        Self::with_options(RuntimeOptions::default())
    }

    /// Create a runtime with explicit options.
    pub fn with_options(options: RuntimeOptions) -> DexResult<Self> {
        // Shared, so that what one runtime has compiled another can run.
        static ENGINE: OnceLock<Engine> = OnceLock::new();
        let engine = match ENGINE.get() {
            Some(engine) => engine.clone(),
            None => {
                let mut config = Config::new();
                config.wasm_component_model(true);
                config.async_support(true);
                config.consume_fuel(true);
                let engine = Engine::new(&config).map_err(|e| {
                    DexError::plugin(format!("Failed to create Wasmtime engine: {e}"))
                })?;
                ENGINE.get_or_init(|| engine).clone()
            }
        };

        Ok(Self { engine, options })
    }

    /// Runtime options in effect.
    pub fn options(&self) -> &RuntimeOptions {
        &self.options
    }

    /// Host interfaces registered for a capability set.
    pub fn imported_interfaces(capabilities: &CapabilitySet) -> Vec<&'static str> {
        let mut interfaces = vec![LOG_INTERFACE, SETTINGS_INTERFACE];
        if capabilities.has(Capability::Storage) {
            interfaces.push(STORAGE_INTERFACE);
        }
        if capabilities.has(Capability::Timers) {
            interfaces.push(TIMERS_INTERFACE);
        }
        if capabilities.has(Capability::Http) {
            interfaces.push(HTTP_INTERFACE);
        }
        if capabilities.has(Capability::WebSocket) {
            interfaces.push(WEBSOCKET_INTERFACE);
        }
        if capabilities.has(Capability::Ui) {
            interfaces.push(UI_INTERFACE);
        }
        interfaces
    }

    /// Instantiate a plugin with empty in-memory settings.
    pub async fn instantiate(&self, plugin: &LoadedPlugin) -> DexResult<PluginInstance> {
        self.instantiate_with_settings(plugin, HashMap::new()).await
    }

    /// Instantiate a plugin with initial string settings.
    pub async fn instantiate_with_settings(
        &self,
        plugin: &LoadedPlugin,
        settings: HashMap<String, String>,
    ) -> DexResult<PluginInstance> {
        let capabilities: CapabilitySet = plugin.manifest.capabilities.iter().copied().collect();
        capabilities
            .check_availability(self.options.native_enabled)
            .map_err(|e| {
                DexError::plugin(format!(
                    "Plugin '{}' cannot run in this mode: {e}",
                    plugin.manifest.name
                ))
            })?;

        let (component, linker, script) = if let Some(main) = &plugin.manifest.main {
            let text = |file: &String, source: &[u8]| {
                String::from_utf8(source.to_vec()).map_err(|_| {
                    DexError::plugin(format!(
                        "Plugin '{}': the script {file} is not UTF-8 text",
                        plugin.manifest.name
                    ))
                })
            };
            let mut files = BTreeMap::new();
            for (file, source) in &plugin.modules {
                files.insert(file.clone(), text(file, source)?);
            }
            files.insert(main.clone(), text(main, &plugin.code)?);
            let values = typed_settings(&plugin.manifest, &settings);
            let permissions = plugin.manifest.held();
            let storage = self
                .options
                .storages
                .open(&plugin.manifest.name, &plugin.path);
            let told = plugin.manifest.told();
            let script = Script::new(
                main.clone(),
                files,
                permissions,
                told,
                values,
                storage,
                self.options.directory.clone(),
            );
            (
                script_host::engine_component(&self.engine)?,
                script_host::linker(&self.engine)?,
                Some(script),
            )
        } else {
            let component = Component::new(&self.engine, &plugin.code).map_err(|e| {
                DexError::plugin(format!(
                    "Failed to compile plugin '{}': {e:#}",
                    plugin.manifest.name
                ))
            })?;
            (component, host::linker(&self.engine, &capabilities)?, None)
        };

        let state = PluginState {
            for_author: self.options.for_author,
            kept_log: Vec::new(),
            manifest: plugin.manifest.clone(),
            capabilities,
            settings,
            storage: HashMap::new(),
            scene: SharedScene::default(),
            script,
            limits: budget::Limits::new(self.options.budget.clone()),
            budget: self.options.budget.clone(),
        };
        let fuel_limit = self.options.fuel_limit;
        let (store, instance) = start(&self.engine, &component, &linker, state, fuel_limit).await?;

        match &store.data().script {
            Some(_) => debug!(plugin = %plugin.manifest.name, "Script plugin started"),
            None => debug!(
                plugin = %plugin.manifest.name,
                interfaces = ?PluginRuntime::imported_interfaces(&store.data().capabilities),
                "Plugin instantiated"
            ),
        }

        Ok(PluginInstance {
            store,
            instance,
            component,
            linker,
            fuel_limit,
            failures: 0,
            poisoned: false,
            stopped: false,
        })
    }
}

/// Instantiate a component around `state` and run its entry point.
async fn start(
    engine: &Engine,
    component: &Component,
    linker: &Linker<PluginState>,
    state: PluginState,
    fuel_limit: u64,
) -> DexResult<(Store<PluginState>, wasmtime::component::Instance)> {
    let name = state.manifest.name.clone();
    let entry_name = state.manifest.entry_function().to_string();
    let mut store = Store::new(engine, state);
    store.limiter(|state| &mut state.limits);
    store
        .set_fuel(fuel_limit)
        .map_err(|e| DexError::plugin(format!("Failed to set fuel for plugin '{name}': {e}")))?;

    let instance = linker
        .instantiate_async(&mut store, component)
        .await
        .map_err(|e| DexError::plugin(format!("Failed to instantiate plugin '{name}': {e:#}")))?;
    let file = store
        .data()
        .script
        .as_ref()
        .map(|s| (s.main.clone(), s.files.clone()));
    if let Some((main, files)) = file {
        let loaded = script_host::load_script(&mut store, &instance, &name, main, files).await;
        save_storage(&store);
        loaded?;
        return Ok((store, instance));
    }
    let entry = instance
        .get_typed_func::<(), ()>(&mut store, &entry_name)
        .map_err(|e| {
            DexError::plugin(format!(
                "Entry point '{entry_name}' not found in plugin '{name}': {e:#}"
            ))
        })?;
    entry.call_async(&mut store, ()).await.map_err(|e| {
        DexError::plugin(format!(
            "Plugin '{name}' trapped in entry '{entry_name}': {e:#}"
        ))
    })?;
    // The component model requires `post-return` after every successful
    // call, even when the guest did not configure a post-return function.
    entry.post_return_async(&mut store).await.map_err(|e| {
        DexError::plugin(format!(
            "Plugin '{name}' failed post-return for entry '{entry_name}': {e:#}"
        ))
    })?;
    Ok((store, instance))
}

/// Write what a script stored during the call that just ended.
fn save_storage(store: &Store<PluginState>) {
    if let Some(script) = &store.data().script {
        script.storage.save();
    }
}
