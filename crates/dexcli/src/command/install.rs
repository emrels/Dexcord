//! `install` and `uninstall`.

use dexcli::launch;
use dexcore::{DexConfig, DexError, DexResult};
use std::path::PathBuf;

pub(crate) async fn install(
    discord_path: Option<PathBuf>,
    native: bool,
    config: &DexConfig,
) -> DexResult<()> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let phoenix = launch::resolve_phoenix_executable(
        discord_path.as_deref(),
        config.proxy.discord_path.as_deref(),
        local_app_data.as_deref(),
    )?;

    let discord_dir = phoenix
        .parent()
        .ok_or_else(|| DexError::config("Could not determine Discord installation directory"))?;

    println!("Installing Dexcord for {}", phoenix.display());
    println!("Target directory: {}", discord_dir.display());

    // Ensure dexhost.dll is built and available next to the CLI
    let current_exe = std::env::current_exe()?;
    let dexhost_src = current_exe
        .parent()
        .map(|p| p.join("dexhost.dll"))
        .unwrap_or_else(|| PathBuf::from("dexhost.dll"));

    if !dexhost_src.exists() {
        return Err(DexError::config(
            "dexhost.dll not found. Build the project first with 'cargo build --release'",
        ));
    }

    if native {
        // For now, copy dexhost.dll to Discord directory for side-loading preparation
        // In the future, this will be renamed to dwmapi.dll with export forwarding
        let dexhost_dst = discord_dir.join("dexhost.dll");
        std::fs::copy(&dexhost_src, &dexhost_dst)?;
        println!(
            "Copied native layer: {} -> {}",
            dexhost_src.display(),
            dexhost_dst.display()
        );

        // Create a marker file to indicate native installation
        let marker = discord_dir.join(".dexcord-native");
        std::fs::write(&marker, "native")?;
        println!("Native layer installation marker created");
    }

    // Update config with Discord path
    let mut new_config = config.clone();
    new_config.proxy.discord_path = Some(phoenix.clone());
    new_config.save(&dexcore::config_dir().join("config.toml"))?;
    println!(
        "Configuration updated: proxy.discord_path = {}",
        phoenix.display()
    );

    println!("\nInstall complete!");
    println!("Run 'dexcord launch' to start Discord with Dexcord.");
    if native {
        println!("Native layer will be injected on launch (requires dexhost.dll).");
    }
    Ok(())
}

pub(crate) async fn uninstall(discord_path: Option<PathBuf>, config: &DexConfig) -> DexResult<()> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let phoenix = launch::resolve_phoenix_executable(
        discord_path.as_deref(),
        config.proxy.discord_path.as_deref(),
        local_app_data.as_deref(),
    )?;

    let discord_dir = phoenix
        .parent()
        .ok_or_else(|| DexError::config("Could not determine Discord installation directory"))?;

    println!("Uninstalling Dexcord from {}", discord_dir.display());

    // Remove native layer files
    let dexhost_dst = discord_dir.join("dexhost.dll");
    if dexhost_dst.exists() {
        std::fs::remove_file(&dexhost_dst)?;
        println!("Removed: {}", dexhost_dst.display());
    }

    let marker = discord_dir.join(".dexcord-native");
    if marker.exists() {
        std::fs::remove_file(&marker)?;
        println!("Removed: {}", marker.display());
    }

    // Clear discord_path from config
    let mut new_config = config.clone();
    new_config.proxy.discord_path = None;
    new_config.save(&dexcore::config_dir().join("config.toml"))?;
    println!("Configuration cleared: proxy.discord_path");

    println!("\nUninstall complete!");
    Ok(())
}
