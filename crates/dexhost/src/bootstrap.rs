//! Bootstrap initialization for Dexcord host (runs on separate thread).

use crate::HostContext;
use dexcore::{data_dir, DexError, DexResult};
use dexnative::NativeLayer;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::runtime::Runtime;
use tracing::{info, warn};

/// Initialize the host context and load plugins.
/// If native layer initialization fails or version mismatch is detected,
/// falls back to proxy-only mode (native = None).
pub fn initialize() -> DexResult<()> {
    info!("Starting Dexcord bootstrap");

    // Find Discord binary
    let discord_path = find_discord_binary()?;
    info!("Found Discord at: {}", discord_path.display());

    // Initialize native layer with version checking
    let native_layer = match initialize_native_layer(discord_path.as_ref()) {
        Ok(layer) => {
            info!("Native layer initialized successfully");
            Some(layer)
        }
        Err(e) => {
            warn!(
                "Native layer initialization failed: {}. Falling back to proxy-only mode.",
                e
            );
            None
        }
    };

    // Initialize host context (with or without native layer)
    let host = Arc::new(HostContext::new(native_layer)?);
    HostContext::set_global(host.clone());

    // Create a tokio runtime for async plugin loading
    let rt = Runtime::new().map_err(|e| DexError::Injection {
        message: format!("Failed to create tokio runtime: {e}"),
    })?;

    // Load plugins
    rt.block_on(async { host.plugin_host.load_plugins().await })?;

    if host.native.is_some() {
        info!("Dexcord bootstrap complete (native mode)");
    } else {
        info!("Dexcord bootstrap complete (proxy-only fallback mode)");
    }
    Ok(())
}

/// Initialize the native layer with version compatibility checking.
fn initialize_native_layer(discord_path: &std::path::Path) -> DexResult<NativeLayer> {
    // Scan signatures
    let native = NativeLayer::initialize(discord_path)?;

    // Check compatibility (will fail if binary hash doesn't match)
    // For first run, we don't have a previous hash to compare against,
    // so we just verify the scan succeeded
    if native.signatures.gateway_registry.is_none() && native.signatures.gpui_functions.is_empty() {
        warn!("No critical signatures found - native layer may not work correctly");
    }

    info!(
        "Native layer scan complete: gateway_registry={:?}, ui_registries={}, gpui_functions={}",
        native.signatures.gateway_registry.is_some(),
        native.signatures.ui_registries.len(),
        native.signatures.gpui_functions.len()
    );

    Ok(native)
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
