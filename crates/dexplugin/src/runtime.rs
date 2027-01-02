//! Plugin runtime: JavaScript and TypeScript, run by the engine component.
//!
//! Each plugin gets its own instance of the engine, with its own store and fuel
//! budget. Traps are reported as [`DexError::Plugin`] and never unwind into the
//! host process.

mod budget;
mod events;
mod instance;
mod log;
mod script_host;

pub use budget::{Budget, Ceilings};
pub use script_host::script_engine_path;

use crate::capability::CapabilitySet;
use crate::directory::SharedDirectory;
use crate::history::SharedHistory;
use crate::manifest::{LoadedPlugin, PluginManifest};
use crate::script::device::NoDevice;
use crate::script::Script;
pub use crate::script::{
    each_name, is_saved_kind, told_first, usable_name, without_kept, Activity, ActivityKind,
    AttachmentChange, Blockable, Device, DeviceAction, NameChange, Named, Presence,
    PresenceChanges, SendAttachment, SendChanges, SendDraft, SendVerdict, SharedDevice, Status,
    ViewChanges,
};
use crate::settings::typed_settings;
use crate::storage::PluginStorages;
use dexcore::scene::Scene;
use dexcore::{DexError, DexResult};
pub use instance::PluginInstance;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use tracing::debug;
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store};

/// Default fuel budget per plugin instance.
pub const DEFAULT_FUEL_LIMIT: u64 = 50_000_000;

/// The engine script plugins run in, looked for next to the running program.
pub const SCRIPT_ENGINE_FILE: &str = "dexjs.wasm";
/// Names another file for it, for tests and development.
pub const SCRIPT_ENGINE_VARIABLE: &str = "DEXCORD_JS_ENGINE";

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
    /// The messages lately given to the client, shared with whoever feeds it.
    pub history: SharedHistory,
    /// What does on this computer what a press asked for. The default does
    /// nothing.
    pub device: SharedDevice,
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
            history: SharedHistory::default(),
            device: std::sync::Arc::new(NoDevice),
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
    /// What the plugin wants drawn.
    pub scene: SharedScene,
    script: Script,
    history: SharedHistory,
    device: SharedDevice,
    for_author: bool,
    /// What the script logged, in a runtime for its author.
    kept_log: Vec<String>,
    limits: budget::Limits,
    budget: Budget,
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

        let main = &plugin.manifest.main;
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
        let component = script_host::engine_component(&self.engine)?;
        let linker = script_host::linker(&self.engine)?;

        let state = PluginState {
            for_author: self.options.for_author,
            kept_log: Vec::new(),
            manifest: plugin.manifest.clone(),
            scene: SharedScene::default(),
            script,
            history: self.options.history.clone(),
            device: self.options.device.clone(),
            limits: budget::Limits::new(self.options.budget.clone()),
            budget: self.options.budget.clone(),
        };
        let fuel_limit = self.options.fuel_limit;
        let (store, instance) = start(&self.engine, &component, &linker, state, fuel_limit).await?;

        debug!(plugin = %plugin.manifest.name, "Script plugin started");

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

/// Instantiate the engine around `state` and load the plugin's script in it.
async fn start(
    engine: &Engine,
    component: &Component,
    linker: &Linker<PluginState>,
    state: PluginState,
    fuel_limit: u64,
) -> DexResult<(Store<PluginState>, wasmtime::component::Instance)> {
    let name = state.manifest.name.clone();
    let mut store = Store::new(engine, state);
    store.limiter(|state| &mut state.limits);
    store
        .set_fuel(fuel_limit)
        .map_err(|e| DexError::plugin(format!("Failed to set fuel for plugin '{name}': {e}")))?;

    let instance = linker
        .instantiate_async(&mut store, component)
        .await
        .map_err(|e| DexError::plugin(format!("Failed to instantiate plugin '{name}': {e:#}")))?;
    let script = &store.data().script;
    let (main, files) = (script.main.clone(), script.files.clone());
    let loaded = script_host::load_script(&mut store, &instance, &name, main, files).await;
    save_storage(&store);
    loaded?;
    Ok((store, instance))
}

/// Write what a script stored during the call that just ended.
fn save_storage(store: &Store<PluginState>) {
    store.data().script.storage.save();
}
