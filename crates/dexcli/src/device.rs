//! Doing on this computer what a press of a plugin's button asked for: the
//! clipboard, opening a link, saving a file. `dexplugin` has already decided
//! that it is allowed.

use dexplugin::runtime::{is_saved_kind, Device, DeviceAction};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::warn;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, ERROR_CANCELLED, HANDLE, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOLDERID_Downloads, FileSaveDialog, IFileSaveDialog, IShellItem, SHGetKnownFolderItem,
    ShellExecuteW, FOS_FORCEFILESYSTEM, KF_FLAG_DEFAULT, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, MessageBoxW, MB_ICONERROR, MB_OK, SW_SHOWNORMAL,
};

/// The clipboard's format for text.
const CF_UNICODETEXT: u32 = 13;
/// Whether a save window is up. One is enough, and a plugin cannot pile them.
static SAVING: AtomicBool = AtomicBool::new(false);

/// This computer.
#[derive(Debug)]
pub struct Desktop;

impl Device for Desktop {
    fn perform(&self, plugin: &str, action: &DeviceAction) -> Result<(), String> {
        match action {
            DeviceAction::Copy(text) => copy(text),
            DeviceAction::Open(link) => {
                open(link.clone());
                Ok(())
            }
            DeviceAction::Save { name, text } => ask_and_save(plugin, name.clone(), text.clone()),
        }
    }
}

fn copy(text: &str) -> Result<(), String> {
    let failed = |_| "the clipboard could not be set".to_string();
    // Windows ends a line with both.
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the block holds `wide.len()` units, is filled while locked and is
    // the clipboard's once it is taken; until then it is freed here.
    unsafe {
        OpenClipboard(HWND::default()).map_err(failed)?;
        let set = EmptyClipboard().and_then(|()| {
            let block = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
            let place = GlobalLock(block).cast::<u16>();
            if place.is_null() {
                let error = windows::core::Error::from_win32();
                let _ = GlobalFree(block);
                return Err(error);
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), place, wide.len());
            // It reports the last unlock as a failure.
            let _ = GlobalUnlock(block);
            if let Err(error) = SetClipboardData(CF_UNICODETEXT, HANDLE(block.0)) {
                let _ = GlobalFree(block);
                return Err(error);
            }
            Ok(())
        });
        let _ = CloseClipboard();
        set.map_err(failed)
    }
}

/// Run `work` on a thread of its own, with COM set up for the shell.
fn on_shell_thread(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        // SAFETY: COM is left as it was found, after `work` has dropped what
        // it made.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        work();
        if com.is_ok() {
            // SAFETY: pairs the call above on this thread.
            unsafe { CoUninitialize() };
        }
    });
}

/// Opening can take the program that opens it a while to start.
fn open(link: String) {
    on_shell_thread(move || {
        let link = HSTRING::from(link);
        // SAFETY: the strings outlive the call.
        let result = unsafe { ShellExecuteW(None, w!("open"), &link, None, None, SW_SHOWNORMAL) };
        // Anything up to 32 is an error.
        if result.0 as usize <= 32 {
            warn!("Windows could not open a link a plugin asked for");
        }
    });
}

/// Show Windows' save window over the one the press was in, and write the file
/// where the user says. The user may say nowhere.
fn ask_and_save(plugin: &str, name: String, text: String) -> Result<(), String> {
    if SAVING.swap(true, Ordering::SeqCst) {
        return Err("a save window is already open".to_string());
    }
    let title = format!("Dexcord: save a file from the plugin {plugin}");
    // SAFETY: takes nothing; the window is only named to Windows.
    let owner = unsafe { GetForegroundWindow() }.0 as isize;
    on_shell_thread(move || {
        let owner = HWND(owner as *mut _);
        let kind = name.rsplit_once('.').map_or("txt", |(_, kind)| kind);
        match choose(owner, &title, &name, kind) {
            Ok(Some(path)) => {
                if write_chosen(&path, kind, &text).is_err() {
                    // SAFETY: the strings are literals.
                    unsafe {
                        MessageBoxW(
                            owner,
                            w!("The file could not be saved."),
                            w!("Dexcord"),
                            MB_OK | MB_ICONERROR,
                        );
                    }
                }
            }
            // The user closed it.
            Ok(None) => {}
            Err(_) => warn!("Windows could not show a save window"),
        }
        SAVING.store(false, Ordering::SeqCst);
    });
    Ok(())
}

/// The path the user picked for `name`, or none.
fn choose(
    owner: HWND,
    title: &str,
    name: &str,
    kind: &str,
) -> windows::core::Result<Option<PathBuf>> {
    let label = HSTRING::from(format!("{} (*.{kind})", kind.to_ascii_uppercase()));
    let pattern = HSTRING::from(format!("*.{kind}"));
    let types = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(label.as_ptr()),
        pszSpec: PCWSTR(pattern.as_ptr()),
    }];
    // SAFETY: a thread with COM set up; every string outlives the window, and
    // the returned path is read and then freed as it must be.
    unsafe {
        // Without it the window is blurred on a scaled screen.
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let window: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        // A place with no path, such as a phone, could not be written to.
        window.SetOptions(window.GetOptions()? | FOS_FORCEFILESYSTEM)?;
        window.SetTitle(&HSTRING::from(title))?;
        window.SetFileTypes(&types)?;
        window.SetDefaultExtension(&HSTRING::from(kind))?;
        window.SetFileName(&HSTRING::from(name))?;
        // Where it starts until the user has saved somewhere else.
        let downloads: windows::core::Result<IShellItem> =
            SHGetKnownFolderItem(&FOLDERID_Downloads, KF_FLAG_DEFAULT, HANDLE::default());
        if let Ok(downloads) = downloads {
            window.SetDefaultFolder(&downloads)?;
        }
        match window.Show(owner) {
            // The user closed it.
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown?,
        }
        let chosen = window.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = chosen.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(chosen.0 as *const _));
        Ok(path.ok())
    }
}

/// Write `text` to the file the user picked, who was asked there before it
/// takes the place of one. A name that is not of a kind that is saved gets
/// `kind` after it, and then nothing is written over: the window asked about
/// the name without it.
pub fn write_chosen(chosen: &Path, kind: &str, text: &str) -> std::io::Result<()> {
    let of_a_saved_kind = chosen
        .extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(is_saved_kind);
    if of_a_saved_kind {
        return fs::write(chosen, text);
    }
    let mut path = chosen.as_os_str().to_owned();
    path.push(".");
    path.push(kind);
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(text.as_bytes())
}
