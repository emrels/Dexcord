//! Bootstrap initialization for Dexcord host (runs on separate thread).

use crate::HostContext;
use dexcore::{data_dir, DexError, DexResult};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

/// Initialize the host context and load plugins.
pub fn initialize() -> DexResult<()> {
    info!("Starting Dexcord bootstrap");

    // Find Discord binary
    let discord_path = find_discord_binary()?;
    info!("Found Discord at: {}", discord_path.display());

    // Initialize host context
    let host = Arc::new(HostContext::new(&discord_path)?);
    HostContext::set_global(host.clone());

    // Load plugins
    host.plugin_host.load_plugins()?;

    info!("Dexcord bootstrap complete");
    Ok(())
}

fn find_discord_binary() -> DexResult<PathBuf> {
    // Try to find Discord.exe in the current process directory
    let mut path = std::env::current_exe().map_err(|e| DexError::Injection {
        message: format!("Failed to get current exe: {e}"),
    })?;

    // If we're injected via side-load, we might be in a different location
    // Walk up to find Discord.exe
    for _ in 0..5 {
        if path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase() == "discord.exe")
            .unwrap_or(false)
        {
            return Ok(path);
        }
        if let Some(parent) = path.parent() {
            path = parent.to_path_buf();
        } else {
            break;
        }
    }

    // Fallback: check common locations
    let mut candidates = vec![data_dir().join("Discord.exe")];
    if let Ok(localappdata) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(localappdata)
                .join("Discord")
                .join("Discord.exe"),
        );
    }

    for candidate in candidates {
        if candidate.exists() {
            return Ok(candidate);
        }
    }

    Err(DexError::Injection {
        message: "Could not locate Discord.exe".to_string(),
    })
}
