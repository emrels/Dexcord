//! Plugin runtime (WASM Component Model).
//!
//! Each plugin gets its own capability-limited [`Linker`], its own store with a
//! fuel budget, and its own settings/storage maps. Guest traps are reported as
//! [`DexError::Plugin`] and never unwind into the host process.

use crate::capability::{Capability, CapabilitySet};
use crate::manifest::{LoadedPlugin, PluginManifest};
pub use crate::script::SendVerdict;
use crate::script::{keeps, typed_settings, verdict, Effect, MessageEvent, Script};
use crate::storage::PluginStorages;
use dexcore::scene::{Scene, COMPOSER_SLOT, MENU_CLOSED, MENU_PRESS, TITLE_BAR_SLOT};
use dexcore::{DexError, DexResult};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{debug, error, info, trace, warn};
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store, StoreContextMut, StoreLimits, StoreLimitsBuilder};

/// Version of the WIT contract shipped with this build.
pub const WIT_VERSION: &str = "0.1.0";

/// The WIT contract, embedded for documentation and tooling.
pub const WIT_CONTRACT: &str = include_str!("../wit/dexcord-plugin.wit");

/// Default fuel budget per plugin instance.
pub const DEFAULT_FUEL_LIMIT: u64 = 50_000_000;

/// Extra fuel for every byte of an event, so that a large body does not exhaust
/// the budget of a plugin that only has to read it.
const FUEL_PER_BYTE: u64 = 500;
/// Most fuel an event's size can add, so that a looping plugin still ends soon.
const MAX_EXTRA_FUEL: u64 = 2_000_000_000;
/// Extra fuel for loading a script's file. It is not measured by the file's
/// size: what QuickJS takes to parse one grows faster than that. A file that
/// loops uses it all up in about half a second.
const LOAD_FUEL: u64 = 5_000_000_000;

/// Failed calls in a row after which a plugin is no longer restarted.
const MAX_FAILURES: u32 = 3;

/// Most memory of the host one plugin may hold.
const MAX_PLUGIN_MEMORY: usize = 128 * 1024 * 1024;

/// Maximum number of bytes forwarded from a plugin log call.
const MAX_LOG_MESSAGE_BYTES: usize = 8 * 1024;

/// Host interface names used by the linker (must match the WIT contract).
pub const LOG_INTERFACE: &str = "dexcord:plugin/log@0.1.0";
pub const SETTINGS_INTERFACE: &str = "dexcord:plugin/settings@0.1.0";
pub const STORAGE_INTERFACE: &str = "dexcord:plugin/storage@0.1.0";
pub const TIMERS_INTERFACE: &str = "dexcord:plugin/timers@0.1.0";
pub const HTTP_INTERFACE: &str = "dexcord:plugin/http@0.1.0";
pub const WEBSOCKET_INTERFACE: &str = "dexcord:plugin/websocket@0.1.0";
pub const UI_INTERFACE: &str = "dexcord:plugin/ui@0.1.0";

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
}

impl Default for RuntimeOptions {
    fn default() -> Self {
        Self {
            native_enabled: false,
            fuel_limit: DEFAULT_FUEL_LIMIT,
            storages: PluginStorages::default(),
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
    limits: StoreLimits,
}

fn memory_limit() -> StoreLimits {
    StoreLimitsBuilder::new()
        .memory_size(MAX_PLUGIN_MEMORY)
        .build()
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

        let (component, linker, script) = if plugin.manifest.main.is_some() {
            let source = String::from_utf8(plugin.code.clone()).map_err(|_| {
                DexError::plugin(format!(
                    "Plugin '{}': the script is not UTF-8 text",
                    plugin.manifest.name
                ))
            })?;
            let values = typed_settings(&plugin.manifest, &settings);
            let permissions = plugin.manifest.permissions.clone();
            let storage = self
                .options
                .storages
                .open(&plugin.manifest.name, &plugin.path);
            let typed = plugin
                .manifest
                .main
                .as_ref()
                .is_some_and(|main| main.ends_with(".ts"));
            let script = Script::new(source, typed, permissions, values, storage);
            (
                self.script_engine()?,
                self.build_script_linker()?,
                Some(script),
            )
        } else {
            let component = Component::new(&self.engine, &plugin.code).map_err(|e| {
                DexError::plugin(format!(
                    "Failed to compile plugin '{}': {e:#}",
                    plugin.manifest.name
                ))
            })?;
            (component, self.build_linker(&capabilities)?, None)
        };

        let state = PluginState {
            manifest: plugin.manifest.clone(),
            capabilities,
            settings,
            storage: HashMap::new(),
            scene: SharedScene::default(),
            script,
            limits: memory_limit(),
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
        })
    }

    /// The compiled script engine, the same for every script plugin.
    fn script_engine(&self) -> DexResult<Component> {
        static COMPILED: OnceLock<Component> = OnceLock::new();
        if let Some(component) = COMPILED.get() {
            return Ok(component.clone());
        }
        let path = std::env::var_os(SCRIPT_ENGINE_VARIABLE)
            .map(PathBuf::from)
            .or_else(|| {
                Some(
                    std::env::current_exe()
                        .ok()?
                        .with_file_name(SCRIPT_ENGINE_FILE),
                )
            })
            .unwrap_or_else(|| PathBuf::from(SCRIPT_ENGINE_FILE));
        let component = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| Component::new(&self.engine, bytes).map_err(|e| format!("{e:#}")))
            .map_err(|why| {
                DexError::plugin(format!(
                    "Script plugins cannot run, no engine at {}: {why}",
                    path.display()
                ))
            })?;
        Ok(COMPILED.get_or_init(|| component).clone())
    }

    /// What the script engine imports. It is the same for every script: what a
    /// plugin may do is decided for each request.
    fn build_script_linker(&self) -> DexResult<Linker<PluginState>> {
        let mut linker = Linker::new(&self.engine);
        let failed = |e| DexError::plugin(format!("Failed to define the script host: {e}"));
        let mut root = linker.root();
        root.func_wrap(
            "host",
            |mut store: StoreContextMut<'_, PluginState>, (request,): (String,)| {
                Ok((answer_script(store.data_mut(), &request),))
            },
        )
        .map_err(failed)?;
        root.func_wrap(
            "now-millis",
            |_store: StoreContextMut<'_, PluginState>, (): ()| Ok((now_millis(),)),
        )
        .map_err(failed)?;
        Ok(linker)
    }

    fn build_linker(&self, capabilities: &CapabilitySet) -> DexResult<Linker<PluginState>> {
        // Note: WASI is intentionally not linked. The Dexcord world imports only
        // the `dexcord:plugin/*` interfaces, so guests get no filesystem,
        // environment or socket access beyond the declared capabilities.
        let mut linker = Linker::new(&self.engine);

        add_log_interface(&mut linker)?;
        add_settings_interface(&mut linker)?;

        if capabilities.has(Capability::Storage) {
            add_storage_interface(&mut linker)?;
        }
        if capabilities.has(Capability::Timers) {
            add_timers_interface(&mut linker)?;
        }
        if capabilities.has(Capability::Http) {
            add_http_interface(&mut linker)?;
        }
        if capabilities.has(Capability::WebSocket) {
            add_websocket_interface(&mut linker)?;
        }
        if capabilities.has(Capability::Ui) {
            add_ui_interface(&mut linker)?;
        }

        Ok(linker)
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
        .map(|s| (s.source.clone(), s.typed));
    if let Some((source, typed)) = file {
        let loaded = load_script(&mut store, &instance, &name, source, typed).await;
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

/// The JavaScript a script's TypeScript comes to.
async fn strip_types(
    store: &mut Store<PluginState>,
    instance: &wasmtime::component::Instance,
    name: &str,
    source: String,
) -> DexResult<String> {
    let failed = |e: wasmtime::Error| DexError::plugin(format!("Plugin '{name}' failed: {e:#}"));
    let strip = instance
        .get_typed_func::<(String,), (Result<String, String>,)>(&mut *store, "strip")
        .map_err(failed)?;
    let (stripped,) = strip
        .call_async(&mut *store, (source,))
        .await
        .map_err(failed)?;
    strip.post_return_async(&mut *store).await.map_err(failed)?;
    stripped.map_err(|why| {
        // None of the file has run, so this holds only what is written in it.
        let why = truncate_message(&why).escape_debug().to_string();
        DexError::plugin(format!("Plugin '{name}' did not start: {why}"))
    })
}

/// Run a script plugin's file, which registers its handlers and rules.
async fn load_script(
    store: &mut Store<PluginState>,
    instance: &wasmtime::component::Instance,
    name: &str,
    source: String,
    typed: bool,
) -> DexResult<()> {
    let failed = |e: wasmtime::Error| DexError::plugin(format!("Plugin '{name}' failed: {e:#}"));
    let left = store.get_fuel().map_err(failed)?;
    store
        .set_fuel(left.saturating_add(LOAD_FUEL))
        .map_err(failed)?;
    let source = if typed {
        strip_types(store, instance, name, source).await?
    } else {
        source
    };
    let load = instance
        .get_typed_func::<(String,), (String,)>(&mut *store, "load")
        .map_err(failed)?;
    let (why,) = load
        .call_async(&mut *store, (source,))
        .await
        .map_err(failed)?;
    load.post_return_async(&mut *store).await.map_err(failed)?;
    if why.is_empty() {
        Ok(())
    } else if store.data().manifest.may_keep_messages() {
        // The reason may be made of a stored message.
        Err(DexError::plugin(format!(
            "Plugin '{name}' did not start; its reason is not shown, as it may hold a message"
        )))
    } else {
        // The script wrote it: keep it short and on one line.
        let why = truncate_message(&why).escape_debug().to_string();
        Err(DexError::plugin(format!(
            "Plugin '{name}' did not start: {why}"
        )))
    }
}

/// Carry out what a script asks for and give it the answer.
fn answer_script(state: &mut PluginState, request: &str) -> String {
    let Some(script) = state.script.as_mut() else {
        return String::new();
    };
    let (answer, effect) = script.ask(request);
    match effect {
        Effect::None | Effect::Answer(_) => {}
        Effect::Show(scene) => state.scene.set(scene),
        Effect::Log { level, text } => log_line(level, &text),
    }
    answer
}

fn log_line(level: u32, message: &str) {
    let message = truncate_message(message);
    match level {
        0 => trace!(target: "dexplugin", "{}", message),
        1 => debug!(target: "dexplugin", "{}", message),
        2 => info!(target: "dexplugin", "{}", message),
        3 => warn!(target: "dexplugin", "{}", message),
        _ => error!(target: "dexplugin", "{}", message),
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

fn add_log_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(LOG_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{LOG_INTERFACE}`: {e}")))?;

    interface
        .func_wrap(
            "log",
            |_store: StoreContextMut<'_, PluginState>, (level, message): (u32, String)| {
                log_line(level, &message);
                Ok(())
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `log`: {e}")))?;

    Ok(())
}

fn add_settings_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(SETTINGS_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{SETTINGS_INTERFACE}`: {e}")))?;

    interface
        .func_wrap(
            "get",
            |store: StoreContextMut<'_, PluginState>, (key,): (String,)| {
                let value = store.data().settings.get(&key).cloned().unwrap_or_default();
                Ok((value,))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `settings.get`: {e}")))?;

    interface
        .func_wrap(
            "set",
            |mut store: StoreContextMut<'_, PluginState>, (key, value): (String, String)| {
                store.data_mut().settings.insert(key, value);
                Ok(())
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `settings.set`: {e}")))?;

    Ok(())
}

fn add_storage_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(STORAGE_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{STORAGE_INTERFACE}`: {e}")))?;

    interface
        .func_wrap(
            "get",
            |store: StoreContextMut<'_, PluginState>, (key,): (String,)| {
                let value = store.data().storage.get(&key).cloned().unwrap_or_default();
                Ok((value,))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `storage.get`: {e}")))?;

    interface
        .func_wrap(
            "set",
            |mut store: StoreContextMut<'_, PluginState>, (key, value): (String, String)| {
                store.data_mut().storage.insert(key, value);
                Ok(())
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `storage.set`: {e}")))?;

    interface
        .func_wrap(
            "delete",
            |mut store: StoreContextMut<'_, PluginState>, (key,): (String,)| {
                store.data_mut().storage.remove(&key);
                Ok(())
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `storage.delete`: {e}")))?;

    Ok(())
}

fn add_timers_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(TIMERS_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{TIMERS_INTERFACE}`: {e}")))?;

    interface
        .func_wrap(
            "now-millis",
            |_store: StoreContextMut<'_, PluginState>, (): ()| Ok((now_millis(),)),
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `timers.now-millis`: {e}")))?;

    Ok(())
}

fn add_http_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(HTTP_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{HTTP_INTERFACE}`: {e}")))?;

    interface
        .func_wrap(
            "request",
            |store: StoreContextMut<'_, PluginState>, (request,): (String,)| {
                let plugin = store.data().manifest.name.clone();
                debug!(plugin = %plugin, bytes = request.len(), "Plugin HTTP request");
                Ok((host_error_envelope(
                    "http transport is not wired into this build",
                ),))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `http.request`: {e}")))?;

    Ok(())
}

fn add_websocket_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(WEBSOCKET_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{WEBSOCKET_INTERFACE}`: {e}")))?;

    interface
        .func_wrap(
            "connect",
            |_store: StoreContextMut<'_, PluginState>, (url,): (String,)| {
                debug!(target: "dexplugin", bytes = url.len(), "Plugin WebSocket connect");
                Ok((host_error_envelope(
                    "websocket transport is not wired into this build",
                ),))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `websocket.connect`: {e}")))?;

    interface
        .func_wrap(
            "send",
            |_store: StoreContextMut<'_, PluginState>, (id, payload): (String, String)| {
                let _ = (id, payload);
                Ok((host_error_envelope(
                    "websocket transport is not wired into this build",
                ),))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `websocket.send`: {e}")))?;

    interface
        .func_wrap(
            "close",
            |_store: StoreContextMut<'_, PluginState>, (id,): (String,)| {
                let _ = id;
                Ok(())
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `websocket.close`: {e}")))?;

    Ok(())
}

fn truncate_message(message: &str) -> String {
    if message.len() <= MAX_LOG_MESSAGE_BYTES {
        return message.to_string();
    }

    let mut boundary = MAX_LOG_MESSAGE_BYTES;
    while boundary > 0 && !message.is_char_boundary(boundary) {
        boundary -= 1;
    }
    format!("{}… [truncated]", &message[..boundary])
}

fn host_error_envelope(message: &str) -> String {
    serde_json::json!({ "error": message }).to_string()
}

/// Add the UI interface: the plugin hands over what it wants drawn.
fn add_ui_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(UI_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{UI_INTERFACE}`: {e}")))?;

    interface
        .func_wrap(
            "set-scene",
            |store: StoreContextMut<'_, PluginState>, (json,): (String,)| {
                // Title bar slots are for script plugins, whose permission
                // for them the user is told about.
                let scene = Scene::parse(&json).and_then(|scene| {
                    if scene.slots.is_empty() && scene.menu.is_none() {
                        Ok(scene)
                    } else {
                        Err(DexError::plugin(
                            "Scene refused: slots and menus are not available",
                        ))
                    }
                });
                let refusal = match scene {
                    Ok(scene) => {
                        store.data().scene.set(scene);
                        String::new()
                    }
                    Err(e) => {
                        debug!(plugin = %store.data().manifest.name, "{e}");
                        e.to_string()
                    }
                };
                Ok((refusal,))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `ui.set-scene`: {e}")))?;

    Ok(())
}

/// Running plugin instance.
pub struct PluginInstance {
    store: Store<PluginState>,
    instance: wasmtime::component::Instance,
    component: Component,
    linker: Linker<PluginState>,
    fuel_limit: u64,
    /// Failed calls since the last successful one. A trap poisons the
    /// instance, so the next call starts a new one.
    failures: u32,
}

impl std::fmt::Debug for PluginInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginInstance")
            .field("plugin", &self.store.data().manifest.name)
            .field("fuel_limit", &self.fuel_limit)
            .finish_non_exhaustive()
    }
}

impl PluginInstance {
    /// Get a typed function exported by the plugin.
    pub fn get_func<Params, Results>(
        &mut self,
        func_name: &str,
    ) -> DexResult<wasmtime::component::TypedFunc<Params, Results>>
    where
        Params: wasmtime::component::ComponentNamedList + wasmtime::component::Lower,
        Results: wasmtime::component::ComponentNamedList + wasmtime::component::Lift,
    {
        self.instance
            .get_typed_func(&mut self.store, func_name)
            .map_err(|e| DexError::plugin(format!("Function '{func_name}' not found: {e:#}")))
    }

    /// Whether the plugin's manifest asks for `capability`.
    pub fn has_capability(&self, capability: Capability) -> bool {
        self.store
            .data()
            .manifest
            .capabilities
            .contains(&capability)
    }

    /// Whether the plugin takes calls to a function with the given name.
    pub fn has_export(&mut self, func_name: &str) -> bool {
        // A stopped plugin takes no more events.
        if self.failures >= MAX_FAILURES {
            return false;
        }
        if let Some(script) = &self.store.data().script {
            return match func_name {
                GATEWAY_MESSAGE_EXPORT => script.reads_messages(),
                UI_EVENT_EXPORT => script.has_interface(),
                _ => false,
            };
        }
        self.instance.get_func(&mut self.store, func_name).is_some()
    }

    /// Call an exported function and trap-isolate the result.
    ///
    /// The fuel budget is reset before every call so one slow event cannot
    /// starve the next one.
    pub async fn call<Params, Results>(
        &mut self,
        func_name: &str,
        params: Params,
    ) -> DexResult<Results>
    where
        Params: wasmtime::component::ComponentNamedList + wasmtime::component::Lower + Send + Sync,
        Results: wasmtime::component::ComponentNamedList
            + wasmtime::component::Lift
            + Send
            + Sync
            + 'static,
    {
        self.call_sized(func_name, params, 0).await
    }

    /// [`Self::call`] for an event carrying `bytes` of data.
    async fn call_sized<Params, Results>(
        &mut self,
        func_name: &str,
        params: Params,
        bytes: usize,
    ) -> DexResult<Results>
    where
        Params: wasmtime::component::ComponentNamedList + wasmtime::component::Lower + Send + Sync,
        Results: wasmtime::component::ComponentNamedList
            + wasmtime::component::Lift
            + Send
            + Sync
            + 'static,
    {
        let plugin = self.store.data().manifest.name.clone();
        if self.failures >= MAX_FAILURES {
            return Err(DexError::plugin(format!(
                "Plugin '{plugin}' is stopped after {MAX_FAILURES} failures in a row"
            )));
        }
        if self.failures > 0 {
            self.restart().await?;
        }
        let extra = (bytes as u64)
            .saturating_mul(FUEL_PER_BYTE)
            .min(MAX_EXTRA_FUEL);
        self.store
            .set_fuel(self.fuel_limit.saturating_add(extra))
            .map_err(|e| DexError::plugin(format!("Failed to refuel plugin: {e}")))?;
        let func = self.get_func::<Params, Results>(func_name)?;

        let called = func.call_async(&mut self.store, params).await;
        save_storage(&self.store);
        let result = match called {
            Ok(result) => result,
            Err(e) => {
                self.failures += 1;
                if self.failures == MAX_FAILURES {
                    error!(plugin = %plugin, "Plugin stopped after repeated failures");
                    // Its buttons would no longer answer.
                    self.store.data().scene.set(Scene::default());
                }
                return Err(DexError::plugin(format!(
                    "Plugin '{plugin}' trapped in '{func_name}': {e:#}"
                )));
            }
        };

        // Required by the component model after every successful call. Errors
        // here mean the instance is poisoned, so surface them to the caller.
        func.post_return_async(&mut self.store).await.map_err(|e| {
            self.failures += 1;
            DexError::plugin(format!(
                "Plugin '{plugin}' failed post-return for '{func_name}': {e:#}"
            ))
        })?;

        self.failures = 0;
        Ok(result)
    }

    /// Replace a poisoned instance, keeping its settings and storage.
    async fn restart(&mut self) -> DexResult<()> {
        let old = self.store.data();
        let state = PluginState {
            manifest: old.manifest.clone(),
            capabilities: old.capabilities.clone(),
            settings: old.settings.clone(),
            storage: old.storage.clone(),
            scene: old.scene.clone(),
            script: old.script.as_ref().map(Script::fresh),
            limits: memory_limit(),
        };
        // `init` draws it again.
        state.scene.set(Scene::default());
        let engine = self.store.engine().clone();
        match start(
            &engine,
            &self.component,
            &self.linker,
            state,
            self.fuel_limit,
        )
        .await
        {
            Ok((store, instance)) => {
                warn!(plugin = %self.manifest_name(), "Restarted a plugin after a failed call");
                (self.store, self.instance) = (store, instance);
                Ok(())
            }
            Err(e) => {
                self.failures += 1;
                Err(e)
            }
        }
    }

    /// Invoke `on-gateway-message` (`direction` is `"c2s"` or `"s2c"`).
    ///
    /// An empty returned string means the frame should be suppressed.
    pub async fn on_gateway_message(
        &mut self,
        direction: &str,
        payload: &str,
    ) -> DexResult<String> {
        if self.store.data().script.is_some() {
            return self.script_gateway_message(direction, payload).await;
        }
        let (out,) = self
            .call_sized::<(String, String), (String,)>(
                GATEWAY_MESSAGE_EXPORT,
                (direction.to_string(), payload.to_string()),
                payload.len(),
            )
            .await?;
        Ok(out)
    }

    /// Give a script plugin the events in a frame. It can only keep a deleted
    /// message; every other frame goes on as it is.
    async fn script_gateway_message(
        &mut self,
        direction: &str,
        payload: &str,
    ) -> DexResult<String> {
        let event = (direction == "s2c")
            .then(|| MessageEvent::parse(payload))
            .flatten()
            .filter(|event| {
                let script = self.store.data().script.as_ref();
                script.is_some_and(|script| script.subscribes(event.name))
            });
        let Some(event) = event else {
            return Ok(payload.to_string());
        };
        let mut kept = Vec::new();
        for (id, data) in event.data() {
            let data = data.to_string();
            let bytes = data.len();
            let answer = self
                .call_sized::<(String, String), (String,)>(
                    "dispatch",
                    (event.name.to_string(), data),
                    bytes,
                )
                .await;
            match answer {
                Ok((answer,)) => {
                    if event.name == "messageDelete" && keeps(&answer) {
                        kept.push(id);
                    }
                }
                Err(e) if kept.is_empty() => return Err(e),
                // What is already kept stays so; the rest is deleted.
                Err(e) => {
                    error!("{e}");
                    break;
                }
            }
        }
        if kept.is_empty() {
            return Ok(payload.to_string());
        }
        Ok(event.without(&kept).unwrap_or_default())
    }

    /// Whether this is a script that is asked about messages being sent.
    pub fn takes_message_send(&self) -> bool {
        self.failures < MAX_FAILURES
            && (self.store.data().script.as_ref())
                .is_some_and(|script| script.subscribes("messageSend"))
    }

    /// Ask a script about a message the user is sending or editing.
    pub async fn on_message_send(
        &mut self,
        channel_id: &str,
        editing: bool,
        content: &str,
    ) -> DexResult<SendVerdict> {
        let data = serde_json::json!({
            "channelId": channel_id,
            "editing": editing,
            "content": content,
        })
        .to_string();
        let bytes = data.len();
        let (answer,) = self
            .call_sized::<(String, String), (String,)>(
                "dispatch",
                ("messageSend".to_string(), data),
                bytes,
            )
            .await?;
        Ok(verdict(&answer).unwrap_or_else(|| {
            let plugin = self.manifest_name();
            warn!(%plugin, "Unreadable answer; the message goes out as it was");
            SendVerdict::Unchanged
        }))
    }

    /// The handle under which the plugin's panels can be read at any time,
    /// also while the plugin is busy.
    pub fn scene(&self) -> SharedScene {
        self.store.data().scene.clone()
    }

    /// Invoke `on-ui-event` for a pressed button.
    pub async fn on_ui_event(&mut self, event_json: &str) -> DexResult<()> {
        if self.store.data().script.is_some() {
            return self.script_ui_event(event_json).await;
        }
        self.call_sized::<(String,), ()>(
            UI_EVENT_EXPORT,
            (event_json.to_string(),),
            event_json.len(),
        )
        .await
    }

    /// Tell a script which of its buttons was pressed, or that its menu was
    /// closed.
    async fn script_ui_event(&mut self, event_json: &str) -> DexResult<()> {
        let event: serde_json::Value = serde_json::from_str(event_json).unwrap_or_default();
        let number = event["button"].as_str().and_then(|b| b.parse::<u64>().ok());
        let (name, data) = match (event["panel"].as_str(), number) {
            (Some(TITLE_BAR_SLOT | COMPOSER_SLOT | MENU_PRESS), Some(button)) => {
                ("press", serde_json::json!({ "button": button }))
            }
            (Some(MENU_CLOSED), Some(opened)) => {
                ("menuClosed", serde_json::json!({ "opened": opened }))
            }
            _ => return Ok(()),
        };
        let data = data.to_string();
        let bytes = data.len();
        self.call_sized::<(String, String), (String,)>("dispatch", (name.to_string(), data), bytes)
            .await?;
        Ok(())
    }

    /// Invoke `on-rest-request`. An empty result leaves the request unchanged.
    pub async fn on_rest_request(&mut self, request_json: &str) -> DexResult<String> {
        let (out,) = self
            .call_sized::<(String,), (String,)>(
                REST_REQUEST_EXPORT,
                (request_json.to_string(),),
                request_json.len(),
            )
            .await?;
        Ok(out)
    }

    /// Invoke `on-rest-response`. An empty result leaves the response unchanged.
    pub async fn on_rest_response(&mut self, response_json: &str) -> DexResult<String> {
        let (out,) = self
            .call_sized::<(String,), (String,)>(
                REST_RESPONSE_EXPORT,
                (response_json.to_string(),),
                response_json.len(),
            )
            .await?;
        Ok(out)
    }

    /// Read the plugin's current settings.
    pub fn settings(&self) -> HashMap<String, String> {
        self.store.data().settings_snapshot()
    }

    /// Read the plugin's current storage.
    pub fn storage(&self) -> HashMap<String, String> {
        self.store.data().storage_snapshot()
    }

    /// Fuel remaining for the next call.
    pub fn fuel_remaining(&mut self) -> DexResult<u64> {
        self.store
            .get_fuel()
            .map_err(|e| DexError::plugin(format!("Failed to read fuel: {e}")))
    }

    /// Reset the fuel budget, e.g. between proxy events.
    pub fn refuel(&mut self) -> DexResult<()> {
        self.store
            .set_fuel(self.fuel_limit)
            .map_err(|e| DexError::plugin(format!("Failed to refuel plugin: {e}")))
    }

    /// Get the plugin's manifest name.
    pub fn manifest_name(&self) -> &str {
        &self.store.data().manifest.name
    }
}
