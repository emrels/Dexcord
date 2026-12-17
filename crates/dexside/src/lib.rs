//! Dexcord side-load proxy DLL (dwmapi.dll forwarder).
//!
//! This DLL is deployed as `dwmapi.dll` in the Discord directory.
//! It forwards all DWM API calls to the system `dwmapi.dll` via export forwarding
//! (defined in `dwmapi.def`), and loads `dexhost.dll` for the native injection layer.

use dexcore::{init_logging, DexResult};
use once_cell::sync::OnceCell;
use parking_lot::RwLock;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use tracing::{error, info, warn};
use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, TRUE};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW, LoadLibraryW};

static DEXHOST_LOADED: OnceCell<RwLock<bool>> = OnceCell::new();

/// Load the main dexhost.dll from the same directory as this DLL.
fn load_dexhost() -> DexResult<()> {
    // Get the path of this DLL (dwmapi.dll in Discord directory)
    let mut path_buf = [0u16; 260];
    let handle = unsafe { GetModuleHandleW(w!("dwmapi.dll")) }
        .map_err(|e| dexcore::DexError::injection(format!("Failed to get module handle: {e}")))?;
    let h_instance = HINSTANCE(handle.0 as _);

    let len = unsafe { GetModuleFileNameW(h_instance, &mut path_buf) };

    if len == 0 {
        return Err(dexcore::DexError::injection("Failed to get module path"));
    }

    let this_dll_path = PathBuf::from(String::from_utf16_lossy(&path_buf[..len as usize]));
    let dir = this_dll_path
        .parent()
        .ok_or_else(|| dexcore::DexError::injection("Failed to get parent directory"))?;

    // Load dexhost.dll from the same directory
    let dexhost_path = dir.join("dexhost.dll");
    if !dexhost_path.exists() {
        warn!("dexhost.dll not found at {}", dexhost_path.display());
        return Ok(()); // Not an error - might be proxy-only mode
    }

    info!("Loading dexhost.dll from {}", dexhost_path.display());
    let dexhost_path_wide: Vec<u16> = dexhost_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let result = unsafe { LoadLibraryW(windows::core::PCWSTR(dexhost_path_wide.as_ptr())) };
    if result.is_err() {
        error!("Failed to load dexhost.dll");
        return Err(dexcore::DexError::injection("Failed to load dexhost.dll"));
    }

    info!("dexhost.dll loaded successfully");
    Ok(())
}

/// Initialize the side-load proxy.
fn initialize_side_load() {
    // Initialize logging early
    let _ = init_logging();
    info!("Dexcord side-load proxy (dwmapi.dll) attached");

    // Mark as loaded
    *DEXHOST_LOADED.get_or_init(|| RwLock::new(false)).write() = true;

    // Load dexhost.dll
    if let Err(e) = load_dexhost() {
        error!("Failed to load dexhost.dll: {}", e);
        // Don't fail - continue with proxy forwarding
    }
}

/// DLL entry point (Windows).
///
/// # Safety
/// This function is called by the Windows loader during DLL load/unload.
/// It must not call any functions that could deadlock the loader lock.
#[no_mangle]
pub unsafe extern "system" fn DllMain(
    _hinst: *mut std::ffi::c_void,
    reason: u32,
    _reserved: *mut std::ffi::c_void,
) -> i32 {
    const DLL_PROCESS_ATTACH: u32 = 1;

    if reason == DLL_PROCESS_ATTACH {
        // Initialize on a separate thread to avoid loader lock issues
        std::thread::spawn(|| {
            initialize_side_load();
        });
    }

    TRUE.0
}
