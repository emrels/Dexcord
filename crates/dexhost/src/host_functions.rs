//! Host functions exposed to WASM plugins.

use dexcore::DexResult;
use wasmtime::component::Linker;
use wasmtime::Store;

/// Add Dexcord host functions to the linker.
pub fn add_host_functions<T>(_linker: &mut Linker<T>) -> DexResult<()> {
    // TODO: Add host functions for:
    // - Gateway event interception
    // - REST API interception
    // - UI element injection
    // - Settings storage
    // - HTTP client
    // - Timers
    // - Logging

    Ok(())
}

/// Host function: log a message from plugin.
pub fn host_log(level: i32, message: &str) {
    // level: 0=error, 1=warn, 2=info, 3=debug, 4=trace
    match level {
        0 => tracing::error!("[plugin] {}", message),
        1 => tracing::warn!("[plugin] {}", message),
        2 => tracing::info!("[plugin] {}", message),
        3 => tracing::debug!("[plugin] {}", message),
        4 => tracing::trace!("[plugin] {}", message),
        _ => tracing::info!("[plugin] {}", message),
    }
}

/// Host function: get plugin setting.
pub fn host_get_setting<T>(
    _store: &mut Store<T>,
    _plugin_name: &str,
    _key: &str,
) -> Option<String> {
    // TODO: Implement via PluginSettings
    None
}

/// Host function: set plugin setting.
pub fn host_set_setting<T>(
    _store: &mut Store<T>,
    _plugin_name: &str,
    _key: &str,
    _value: &str,
) -> DexResult<()> {
    // TODO: Implement via PluginSettings
    Ok(())
}
