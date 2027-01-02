//! DLL injection utilities for native layer deployment.

use dexcore::{DexError, DexResult};
use std::path::Path;
use tracing::{info, warn};
use windows::core::PCSTR;
use windows::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_EVENT};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32First, Module32Next, Process32First, Process32Next,
    MODULEENTRY32, PROCESSENTRY32, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{
    CreateRemoteThread, OpenProcess, WaitForSingleObject, INFINITE, PROCESS_CREATE_THREAD,
    PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
};

// WriteProcessMemory is not available in windows-rs 0.58, define it locally
#[inline]
unsafe fn write_process_memory(
    h_process: HANDLE,
    lp_base_address: *mut core::ffi::c_void,
    lp_buffer: *const core::ffi::c_void,
    n_size: usize,
    lp_number_of_bytes_written: *mut usize,
) -> windows::core::Result<()> {
    windows_targets::link!("kernel32.dll" "system" fn WriteProcessMemory(
        h_process: HANDLE,
        lp_base_address: *mut core::ffi::c_void,
        lp_buffer: *const core::ffi::c_void,
        n_size: usize,
        lp_number_of_bytes_written: *mut usize,
    ) -> windows::Win32::Foundation::BOOL);
    WriteProcessMemory(
        h_process,
        lp_base_address,
        lp_buffer,
        n_size,
        lp_number_of_bytes_written,
    )
    .ok()
}

/// Convert a Windows ANSI string (fixed i8 array) to Rust String.
fn ansi_to_string(ansi: &[i8]) -> String {
    let len = ansi.iter().position(|&c| c == 0).unwrap_or(ansi.len());
    // SAFETY: We're converting from a known-length slice of i8 (which is equivalent to u8 for ASCII)
    let bytes = unsafe { std::slice::from_raw_parts(ansi.as_ptr() as *const u8, len) };
    String::from_utf8_lossy(bytes).to_string()
}

/// Find a process by executable name (case-insensitive).
pub fn find_process_by_name(name: &str) -> DexResult<Option<u32>> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|e| DexError::injection(format!("Failed to create process snapshot: {e}")))?;
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(DexError::injection("Failed to create process snapshot"));
    }

    let mut entry = PROCESSENTRY32 {
        dwSize: std::mem::size_of::<PROCESSENTRY32>() as u32,
        ..Default::default()
    };

    let mut result = None;
    unsafe {
        if Process32First(snapshot, &mut entry).is_ok() {
            loop {
                let exe_name = ansi_to_string(&entry.szExeFile).to_lowercase();
                if exe_name == name.to_lowercase() {
                    result = Some(entry.th32ProcessID);
                    break;
                }
                if Process32Next(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
    }
    Ok(result)
}

/// Find the base address of a module in a process.
pub fn find_module_base_address(pid: u32, module_name: &str) -> DexResult<Option<usize>> {
    let snapshot =
        unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) }
            .map_err(|e| DexError::injection(format!("Failed to create module snapshot: {e}")))?;
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(DexError::injection("Failed to create module snapshot"));
    }

    let mut entry = MODULEENTRY32 {
        dwSize: std::mem::size_of::<MODULEENTRY32>() as u32,
        ..Default::default()
    };

    let mut result = None;
    unsafe {
        if Module32First(snapshot, &mut entry).is_ok() {
            loop {
                let mod_name = ansi_to_string(&entry.szModule).to_lowercase();
                if mod_name == module_name.to_lowercase() {
                    result = Some(entry.modBaseAddr as usize);
                    break;
                }
                if Module32Next(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
    }
    Ok(result)
}

/// Inject a DLL into a target process using CreateRemoteThread + LoadLibrary.
///
/// This is the standard Windows DLL injection technique.
pub fn inject_dll(pid: u32, dll_path: &Path) -> DexResult<()> {
    let dll_path_str = dll_path
        .to_str()
        .ok_or_else(|| DexError::injection("DLL path contains invalid UTF-8"))?;

    info!("Injecting {} into process {}", dll_path.display(), pid);

    // Open target process with required permissions
    let process_handle = unsafe {
        OpenProcess(
            PROCESS_CREATE_THREAD
                | PROCESS_QUERY_INFORMATION
                | PROCESS_VM_OPERATION
                | PROCESS_VM_WRITE
                | PROCESS_VM_READ,
            false,
            pid,
        )
    }
    .map_err(|e| DexError::injection(format!("Failed to open process: {e}")))?;

    // Allocate memory in target process for the DLL path, as the UTF-16
    // string `LoadLibraryW` reads.
    let path_bytes: Vec<u8> = dll_path_str
        .encode_utf16()
        .chain(Some(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let remote_path = unsafe {
        VirtualAllocEx(
            process_handle,
            None,
            path_bytes.len(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        )
    };
    if remote_path.is_null() {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(process_handle) };
        return Err(DexError::injection(
            "Failed to allocate memory in target process",
        ));
    }

    // Write DLL path to target process memory
    let mut bytes_written = 0;
    let write_ok = unsafe {
        write_process_memory(
            process_handle,
            remote_path,
            path_bytes.as_ptr() as _,
            path_bytes.len(),
            &mut bytes_written,
        )
    };
    if write_ok.is_err() || bytes_written != path_bytes.len() {
        let _ = unsafe { VirtualFreeEx(process_handle, remote_path, 0, MEM_RELEASE) };
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(process_handle) };
        return Err(DexError::injection(
            "Failed to write DLL path to target process",
        ));
    }

    // Get LoadLibraryW address (same in all processes due to ASLR on kernel32)
    let kernel32 = unsafe { GetModuleHandleW(windows::core::w!("kernel32.dll")) }
        .map_err(|e| DexError::injection(format!("Failed to get kernel32 handle: {e}")))?;
    #[allow(clippy::manual_c_str_literals)]
    let load_library_w = unsafe { GetProcAddress(kernel32, PCSTR(b"LoadLibraryW\0".as_ptr())) };
    if load_library_w.is_none() {
        let _ = unsafe { VirtualFreeEx(process_handle, remote_path, 0, MEM_RELEASE) };
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(process_handle) };
        return Err(DexError::injection("Failed to get LoadLibraryW address"));
    }

    // Create remote thread to call LoadLibraryW
    let thread_handle = unsafe {
        CreateRemoteThread(
            process_handle,
            None,
            0,
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
            >(load_library_w.unwrap())),
            Some(remote_path),
            0,
            None,
        )
    }
    .map_err(|e| DexError::injection(format!("Failed to create remote thread: {e}")))?;

    // Wait for injection to complete
    let wait_result = unsafe { WaitForSingleObject(thread_handle, INFINITE) };
    if wait_result != WAIT_EVENT(0) {
        warn!("WaitForSingleObject returned {:?}", wait_result);
    }

    // Clean up
    let _ = unsafe { VirtualFreeEx(process_handle, remote_path, 0, MEM_RELEASE) };
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(thread_handle) };
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(process_handle) };

    info!("DLL injection completed successfully");
    Ok(())
}

/// Inject `dll_path`, retrying until the module is really there: a load made
/// while the target is still starting can fail without any error.
pub fn inject_until_loaded(pid: u32, dll_path: &Path) -> DexResult<()> {
    let name = dll_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| DexError::injection("DLL path has no file name"))?;
    for _ in 0..30 {
        inject_dll(pid, dll_path)?;
        // Listing modules fails while a process is still loading them, so
        // an error only means "look again".
        if matches!(find_module_base_address(pid, name), Ok(Some(_))) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(DexError::injection(format!(
        "{name} did not load into process {pid}"
    )))
}

/// Wait for a process to start and return its PID.
pub fn wait_for_process(name: &str, timeout_secs: u64) -> DexResult<u32> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    loop {
        if let Some(pid) = find_process_by_name(name)? {
            return Ok(pid);
        }
        if std::time::Instant::now() >= deadline {
            return Err(DexError::injection(format!(
                "Timed out waiting for process {}",
                name
            )));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Check if a DLL is already loaded in a process.
pub fn is_dll_loaded(pid: u32, dll_name: &str) -> DexResult<bool> {
    Ok(find_module_base_address(pid, dll_name)?.is_some())
}

/// Ends the tied process when dropped, and when this process ends however
/// it ends: Windows closes the job with the last handle to it.
#[derive(Debug)]
pub struct ChildGuard(HANDLE);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        // SAFETY: the job handle is owned by this value and closed once.
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

// SAFETY: a job handle may be used and closed from any thread.
unsafe impl Send for ChildGuard {}

/// Put the process behind `process` in a job that does not outlive the guard.
pub fn tie_to_this_process(process: std::os::windows::io::RawHandle) -> DexResult<ChildGuard> {
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
    };
    let failed = |e: windows::core::Error| DexError::config(format!("Job object: {e}"));
    // SAFETY: an unnamed job with default security.
    let job = unsafe { CreateJobObjectW(None, None) }.map_err(failed)?;
    let guard = ChildGuard(job);
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    // What the process starts is not tied: a browser the proxy opens for a
    // plugin's link must not be closed with Discord.
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
    // SAFETY: `limits` is the structure this information class takes, with its
    // size; the process handle is the caller's open child.
    unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::addr_of!(limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
        .map_err(failed)?;
        AssignProcessToJobObject(job, HANDLE(process.cast())).map_err(failed)?;
    }
    Ok(guard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_current_process() {
        // Current process should be findable
        let current_exe = std::env::current_exe().unwrap();
        let name = current_exe
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let pid = find_process_by_name(&name).unwrap();
        assert!(pid.is_some());
        assert_eq!(pid.unwrap(), std::process::id());
    }
}
