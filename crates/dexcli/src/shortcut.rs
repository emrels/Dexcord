//! The Start menu's shortcut, which starts Dexcord without a terminal.

use dexcore::{DexError, DexResult};
use std::path::{Path, PathBuf};
use std::process::Command;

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
                  $link.Arguments = 'launch --wait-on-error'; \
                  $link.WorkingDirectory = (Split-Path -Parent $env:DEXCORD_PROGRAM); \
                  $link.WindowStyle = $env:DEXCORD_WINDOW; \
                  $link.Save()";
    let status =
        Command::new(Path::new(&system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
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

/// Where the shortcut of `folder` is, if there is one.
pub fn shortcut_in(folder: &Path) -> Option<PathBuf> {
    let link = folder.join(NAME);
    link.is_file().then_some(link)
}
