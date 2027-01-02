//! Dexcord host DLL - injected into Discord process.
//! Installs the native management menu on verified builds.

pub mod bootstrap;
mod consent;
mod details;
mod panels;
mod preferences;
mod settings;
use bootstrap::initialize;
use dexcore::init_logging;
use tracing::{error, info};
use windows::Win32::Foundation::TRUE;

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
