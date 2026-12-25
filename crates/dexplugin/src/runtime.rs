//! Plugin runtime (WASM Component Model).
//!
//! Each plugin gets its own capability-limited [`Linker`], its own store with a
//! fuel budget, and its own settings/storage maps. Guest traps are reported as
//! [`DexError::Plugin`] and never unwind into the host process.

use crate::capability::{Capability, CapabilitySet};
use crate::manifest::{LoadedPlugin, PluginManifest};
use dexcore::{DexError, DexResult};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{debug, error, info, trace, warn};
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store, StoreContextMut};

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

/// Failed calls in a row after which a plugin is no longer restarted.
const MAX_FAILURES: u32 = 3;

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
pub const NATIVE_INTERFACE: &str = "dexcord:plugin/native@0.1.0";

/// Export names defined by the plugin world.
pub const GATEWAY_MESSAGE_EXPORT: &str = "on-gateway-message";
pub const REST_REQUEST_EXPORT: &str = "on-rest-request";
pub const REST_RESPONSE_EXPORT: &str = "on-rest-response";

/// Runtime configuration shared by every plugin instance.
#[derive(Debug, Clone)]
pub struct RuntimeOptions {
    /// Whether the native layer is available (gates the `ui`/`native` capabilities).
    pub native_enabled: bool,
    /// Fuel budget granted to each plugin instance.
    pub fuel_limit: u64,
}

impl Default for RuntimeOptions {
    fn default() -> Self {
        Self {
            native_enabled: false,
            fuel_limit: DEFAULT_FUEL_LIMIT,
        }
    }
}

/// Plugin runtime (engine + per-plugin linker construction).
pub struct PluginRuntime {
    engine: Engine,
    options: RuntimeOptions,
}

/// Per-plugin state stored inside the Wasmtime store.
pub struct PluginState {
    pub manifest: PluginManifest,
    pub capabilities: CapabilitySet,
    pub settings: HashMap<String, String>,
    pub storage: HashMap<String, String>,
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
        let mut config = Config::new();
        config.wasm_component_model(true);
        config.async_support(true);
        config.consume_fuel(true);

        let engine = Engine::new(&config)
            .map_err(|e| DexError::plugin(format!("Failed to create Wasmtime engine: {e}")))?;

        Ok(Self { engine, options })
    }

    /// Runtime options in effect.
    pub fn options(&self) -> &RuntimeOptions {
        &self.options
    }

    /// Host interfaces registered for a capability set.
    pub fn imported_interfaces(
        capabilities: &CapabilitySet,
        native_enabled: bool,
    ) -> Vec<&'static str> {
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
        if native_enabled {
            if capabilities.has(Capability::Ui) {
                interfaces.push(UI_INTERFACE);
            }
            if capabilities.has(Capability::Native) {
                interfaces.push(NATIVE_INTERFACE);
            }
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

        let component = Component::new(&self.engine, &plugin.wasm_bytes).map_err(|e| {
            DexError::plugin(format!(
                "Failed to compile plugin '{}': {e:#}",
                plugin.manifest.name
            ))
        })?;

        let linker = self.build_linker(&capabilities)?;

        let state = PluginState {
            manifest: plugin.manifest.clone(),
            capabilities,
            settings,
            storage: HashMap::new(),
        };
        let fuel_limit = self.options.fuel_limit;
        let (store, instance) = start(&self.engine, &component, &linker, state, fuel_limit).await?;

        debug!(
            plugin = %plugin.manifest.name,
            interfaces = ?PluginRuntime::imported_interfaces(&store.data().capabilities, self.options.native_enabled),
            "Plugin instantiated"
        );

        Ok(PluginInstance {
            store,
            instance,
            component,
            linker,
            fuel_limit,
            failures: 0,
        })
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
        if self.options.native_enabled {
            if capabilities.has(Capability::Ui) {
                add_ui_interface(&mut linker)?;
            }
            if capabilities.has(Capability::Native) {
                add_native_interface(&mut linker)?;
            }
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
    store
        .set_fuel(fuel_limit)
        .map_err(|e| DexError::plugin(format!("Failed to set fuel for plugin '{name}': {e}")))?;

    let instance = linker
        .instantiate_async(&mut store, component)
        .await
        .map_err(|e| DexError::plugin(format!("Failed to instantiate plugin '{name}': {e:#}")))?;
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

fn add_log_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(LOG_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{LOG_INTERFACE}`: {e}")))?;

    interface
        .func_wrap(
            "log",
            |_store: StoreContextMut<'_, PluginState>, (level, message): (u32, String)| {
                let message = truncate_message(&message);
                match level {
                    0 => trace!(target: "dexplugin", "{}", message),
                    1 => debug!(target: "dexplugin", "{}", message),
                    2 => info!(target: "dexplugin", "{}", message),
                    3 => warn!(target: "dexplugin", "{}", message),
                    _ => error!(target: "dexplugin", "{}", message),
                }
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
            |_store: StoreContextMut<'_, PluginState>, (): ()| {
                let millis = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                Ok((millis,))
            },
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

/// Add UI interface for native UI injection.
fn add_ui_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(UI_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{UI_INTERFACE}`: {e}")))?;

    // div-new: func() -> u64
    interface
        .func_wrap(
            "div-new",
            |_store: StoreContextMut<'_, PluginState>, (): ()| {
                // TODO: Call into native layer to create Div
                // For now, return 0 (null pointer) - will be implemented when native layer is wired
                Ok((0u64,))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `ui.div-new`: {e}")))?;

    // div-set-text: func(div: u64, text: string)
    interface
        .func_wrap(
            "div-set-text",
            |_store: StoreContextMut<'_, PluginState>, (div, text): (u64, String)| {
                // TODO: Call into native layer to set text on Div
                let _ = (div, text);
                Ok(())
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `ui.div-set-text`: {e}")))?;

    // div-add-child: func(div: u64, child: u64)
    interface
        .func_wrap(
            "div-add-child",
            |_store: StoreContextMut<'_, PluginState>, (div, child): (u64, u64)| {
                // TODO: Call into native layer to add child
                let _ = (div, child);
                Ok(())
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `ui.div-add-child`: {e}")))?;

    // div-into-any-element: func(div: u64) -> u64
    interface
        .func_wrap(
            "div-into-any-element",
            |_store: StoreContextMut<'_, PluginState>, (div,): (u64,)| {
                // TODO: Call into native layer to convert Div to AnyElement
                let _ = div;
                Ok((0u64,))
            },
        )
        .map_err(|e| {
            DexError::plugin(format!("Failed to define `ui.div-into-any-element`: {e}"))
        })?;

    // registry-insert: func(registry: string, element: u64)
    interface
        .func_wrap(
            "registry-insert",
            |_store: StoreContextMut<'_, PluginState>, (registry, element): (String, u64)| {
                // TODO: Call into native layer to insert element into registry
                let _ = (registry, element);
                Ok(())
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `ui.registry-insert`: {e}")))?;

    // registry-remove: func(registry: string, element: u64)
    interface
        .func_wrap(
            "registry-remove",
            |_store: StoreContextMut<'_, PluginState>, (registry, element): (String, u64)| {
                // TODO: Call into native layer to remove element from registry
                let _ = (registry, element);
                Ok(())
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `ui.registry-remove`: {e}")))?;

    Ok(())
}

/// Add native interface for direct FFI access.
fn add_native_interface(linker: &mut Linker<PluginState>) -> DexResult<()> {
    let mut interface = linker
        .instance(NATIVE_INTERFACE)
        .map_err(|e| DexError::plugin(format!("Failed to define `{NATIVE_INTERFACE}`: {e}")))?;

    // call: func(name: string, args: string) -> string
    interface
        .func_wrap(
            "call",
            |_store: StoreContextMut<'_, PluginState>, (name, args): (String, String)| {
                // TODO: Call recovered function by name with args
                let _ = (name, args);
                Ok((host_error_envelope("native FFI not yet wired"),))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `native.call`: {e}")))?;

    // get-function-address: func(name: string) -> u64
    interface
        .func_wrap(
            "get-function-address",
            |_store: StoreContextMut<'_, PluginState>, (name,): (String,)| {
                // TODO: Return address of recovered function
                let _ = name;
                Ok((0u64,))
            },
        )
        .map_err(|e| {
            DexError::plugin(format!(
                "Failed to define `native.get-function-address`: {e}"
            ))
        })?;

    // read-memory: func(address: u64, size: u32) -> string
    interface
        .func_wrap(
            "read-memory",
            |_store: StoreContextMut<'_, PluginState>, (address, size): (u64, u32)| {
                // TODO: Read memory at address
                let _ = (address, size);
                Ok((host_error_envelope("native FFI not yet wired"),))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `native.read-memory`: {e}")))?;

    // write-memory: func(address: u64, data: string) -> bool
    interface
        .func_wrap(
            "write-memory",
            |_store: StoreContextMut<'_, PluginState>, (address, data): (u64, String)| {
                // TODO: Write memory at address
                let _ = (address, data);
                Ok((false,))
            },
        )
        .map_err(|e| DexError::plugin(format!("Failed to define `native.write-memory`: {e}")))?;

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

    /// Whether the plugin takes calls to a function with the given name.
    pub fn has_export(&mut self, func_name: &str) -> bool {
        // A stopped plugin takes no more events.
        if self.failures >= MAX_FAILURES {
            return false;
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

        let result = match func.call_async(&mut self.store, params).await {
            Ok(result) => result,
            Err(e) => {
                self.failures += 1;
                if self.failures == MAX_FAILURES {
                    error!(plugin = %plugin, "Plugin stopped after repeated failures");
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
        };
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
        let (out,) = self
            .call_sized::<(String, String), (String,)>(
                GATEWAY_MESSAGE_EXPORT,
                (direction.to_string(), payload.to_string()),
                payload.len(),
            )
            .await?;
        Ok(out)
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
