//! The `dexcord:plugin/*` host interfaces a component plugin imports.

use super::PluginState;
use crate::capability::{Capability, CapabilitySet};
use dexcore::scene::Scene;
use dexcore::{DexError, DexResult};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{debug, error, info, trace, warn};
use wasmtime::component::Linker;
use wasmtime::{Engine, StoreContextMut};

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

/// A linker with exactly the interfaces `capabilities` asks for.
pub(super) fn linker(
    engine: &Engine,
    capabilities: &CapabilitySet,
) -> DexResult<Linker<PluginState>> {
    // Note: WASI is intentionally not linked. The Dexcord world imports only
    // the `dexcord:plugin/*` interfaces, so guests get no filesystem,
    // environment or socket access beyond the declared capabilities.
    let mut linker = Linker::new(engine);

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

pub(super) fn log_line(level: u32, message: &str) {
    let message = truncate_message(message);
    match level {
        0 => trace!(target: "dexplugin", "{}", message),
        1 => debug!(target: "dexplugin", "{}", message),
        2 => info!(target: "dexplugin", "{}", message),
        3 => warn!(target: "dexplugin", "{}", message),
        _ => error!(target: "dexplugin", "{}", message),
    }
}

pub(super) fn now_millis() -> u64 {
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

pub(super) fn truncate_message(message: &str) -> String {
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
