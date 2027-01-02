//! Doing on this computer what a press of a plugin's button asked for: the
//! clipboard, opening a link, saving a file. `dexplugin` has already decided
//! that it is allowed.

use dexplugin::runtime::{Device, DeviceAction};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use tracing::warn;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Shell::{
    FOLDERID_Downloads, SHGetKnownFolderPath, ShellExecuteW, KF_FLAG_DEFAULT,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// The clipboard's format for text.
const CF_UNICODETEXT: u32 = 13;
/// Most files of one name before saving is given up.
const MAX_SAME_NAME: u32 = 100;

/// This computer.
#[derive(Debug)]
pub struct Desktop;

impl Device for Desktop {
    fn perform(&self, action: &DeviceAction) -> Result<(), String> {
        match action {
            DeviceAction::Copy(text) => copy(text),
            DeviceAction::Open(link) => {
                open(link.clone());
                Ok(())
            }
            DeviceAction::Save { name, text } => save_new(&downloads()?, name, text),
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

/// Opening can take the program that opens it a while to start.
fn open(link: String) {
    std::thread::spawn(move || {
        let link = HSTRING::from(link);
        // SAFETY: the strings outlive the call; COM is left as it was found.
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let result = ShellExecuteW(None, w!("open"), &link, None, None, SW_SHOWNORMAL);
            // Anything up to 32 is an error.
            if result.0 as usize <= 32 {
                warn!("Windows could not open a link a plugin asked for");
            }
            if com.is_ok() {
                CoUninitialize();
            }
        }
    });
}

fn downloads() -> Result<PathBuf, String> {
    let failed = || "there is no downloads folder".to_string();
    // SAFETY: the returned string is read and then freed as it must be.
    unsafe {
        let folder = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None)
            .map_err(|_| failed())?;
        let path = folder.to_string();
        CoTaskMemFree(Some(folder.0 as *const _));
        path.map(PathBuf::from).map_err(|_| failed())
    }
}

/// Write `text` to a new file in `folder`, of `name` or, where that is taken,
/// of it with a number. Nothing there is written over.
pub fn save_new(folder: &Path, name: &str, text: &str) -> Result<(), String> {
    let failed = |_| "the file could not be saved".to_string();
    let (stem, kind) = name.rsplit_once('.').unwrap_or((name, "txt"));
    for number in 1..=MAX_SAME_NAME {
        let path = match number {
            1 => folder.join(name),
            _ => folder.join(format!("{stem} ({number}).{kind}")),
        };
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let written = file.write_all(text.as_bytes());
                if written.is_err() {
                    drop(file);
                    let _ = fs::remove_file(&path);
                }
                return written.map_err(failed);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(failed(e)),
        }
    }
    Err("there are too many files of this name".to_string())
}
