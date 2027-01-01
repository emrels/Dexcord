//! The Start menu's shortcut, which starts Dexcord without a terminal, and what
//! is shown when that fails.

use dexcore::{DexError, DexResult};
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{w, HSTRING};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

const NAME: &str = "Dexcord.lnk";
/// A window that starts minimized, in the words of the Windows shell.
const MINIMIZED: &str = "7";

/// The user's own Start menu.
pub fn start_menu() -> Option<PathBuf> {
    let roaming = std::env::var_os("APPDATA")?;
    Some(Path::new(&roaming).join(r"Microsoft\Windows\Start Menu\Programs"))
}

/// Put a shortcut to `program launch` in `folder`.
pub fn add_shortcut(folder: &Path, program: &Path) -> DexResult<PathBuf> {
    let link = folder.join(NAME);
    let system =
        std::env::var_os("SystemRoot").ok_or_else(|| DexError::config("SystemRoot is not set"))?;
    // The paths are handed over in the environment: none is read as a command.
    let script =
        "$link = (New-Object -ComObject WScript.Shell).CreateShortcut($env:DEXCORD_LINK); \
                  $link.TargetPath = $env:DEXCORD_PROGRAM; \
                  $link.Arguments = 'launch --show-errors'; \
                  $link.WorkingDirectory = (Split-Path -Parent $env:DEXCORD_PROGRAM); \
                  $link.WindowStyle = $env:DEXCORD_WINDOW; \
                  $link.Save()";
    let status =
        Command::new(Path::new(&system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            // A terminal of PowerShell 7 would point this one at its modules.
            .env_remove("PSModulePath")
            .env("DEXCORD_LINK", &link)
            .env("DEXCORD_PROGRAM", program)
            .env("DEXCORD_WINDOW", MINIMIZED)
            .status()?;
    if !status.success() || !link.is_file() {
        return Err(DexError::config(format!(
            "Cannot make the shortcut {}",
            link.display()
        )));
    }
    Ok(link)
}

/// Say in a window of its own why Dexcord did not start: the shortcut's window
/// is minimized and closes with the program. Returns once it is dismissed.
pub fn show_error(error: &DexError) {
    let text = HSTRING::from(format!("Dexcord did not start:\n\n{error}"));
    // SAFETY: both are terminated strings that outlive the call, and there is
    // no owner window.
    unsafe {
        MessageBoxW(None, &text, w!("Dexcord"), MB_OK | MB_ICONERROR);
    }
}

/// Where the shortcut of `folder` is, if there is one.
pub fn shortcut_in(folder: &Path) -> Option<PathBuf> {
    let link = folder.join(NAME);
    link.is_file().then_some(link)
}
