//! Dexcord host DLL - injected into Discord process.
//! Embeds Wasmtime for plugin runtime and bridges to native GPUI bindings.

pub mod bootstrap;
pub mod host_functions;
pub mod plugin_host;

use bootstrap::initialize;
use dexcore::{init_logging, DexResult};
use once_cell::sync::OnceCell;
use parking_lot::RwLock;
use std::sync::Arc;
use tracing::{error, info, warn};
use windows::Win32::Foundation::TRUE;

static HOST: OnceCell<RwLock<Option<Arc<HostContext>>>> = OnceCell::new();

/// Host context shared across the injected DLL.
pub struct HostContext {
    pub native: Option<dexnative::NativeLayer>,
    pub plugin_host: plugin_host::PluginHost,
}

impl HostContext {
    /// Initialize the host context.
    pub fn new(discord_path: &std::path::Path) -> DexResult<Self> {
        info!("Initializing Dexcord host context");

        // Initialize native layer (may fail if signatures don't match)
        let native = match dexnative::NativeLayer::initialize(discord_path) {
            Ok(layer) => {
                info!("Native layer initialized successfully");
                Some(layer)
            }
            Err(e) => {
                warn!("Native layer initialization failed: {}", e);
                None
            }
        };

        let plugin_host =
            plugin_host::PluginHost::new(native.as_ref().map(|n| Arc::new(n.gpui.clone())))?;

        Ok(Self {
            native,
            plugin_host,
        })
    }

    /// Get the global host context.
    pub fn global() -> Option<Arc<Self>> {
        HOST.get()?.read().clone()
    }

    /// Set the global host context.
    pub fn set_global(ctx: Arc<Self>) {
        HOST.get_or_init(|| RwLock::new(None)).write().replace(ctx);
    }
}

/// DLL entry point (Windows).
///
/// # Safety
/// This function is called by the Windows loader during DLL load/unload.
/// It must not call any functions that could deadlock the loader lock.
/// We only spawn a thread here to avoid blocking the loader.
#[cfg(target_os = "windows")]
#[no_mangle]
pub unsafe extern "system" fn DllMain(
    _hinst: *mut std::ffi::c_void,
    reason: u32,
    _reserved: *mut std::ffi::c_void,
) -> i32 {
    const DLL_PROCESS_ATTACH: u32 = 1;

    if reason == DLL_PROCESS_ATTACH {
        // Initialize logging early
        let _ = init_logging();
        info!("Dexcord host DLL attached");

        // Spawn initialization on a separate thread to avoid loader lock
        std::thread::spawn(|| {
            if let Err(e) = initialize() {
                error!("Dexcord bootstrap failed: {}", e);
            }
        });
    }

    TRUE.0
}
