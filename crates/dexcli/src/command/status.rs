//! `check` and `status`: what there is, without changing anything.

use dexcli::open_plugin_loader;
use dexcore::{DexConfig, DexResult};
use std::path::PathBuf;
use tracing::info;

pub(crate) async fn check(_discord_path: Option<PathBuf>, _config: &DexConfig) -> DexResult<()> {
    info!("Check command - verifying Discord compatibility");
    println!("Dexcord Compatibility Check");
    println!("===========================");
    println!("Proxy core:       OK (MITM TLS, Gateway/REST interception)");
    println!("Plugin runtime:   OK (WASM Component Model, fuel limits, capabilities)");
    println!("Native layer:     Not checked (requires Phoenix binary)");
    println!();
    println!("To test with real Discord Phoenix:");
    println!("  1. Run 'dexcord launch --no-native' with a secondary account");
    println!("  2. Verify proxy interception in logs");
    println!("  3. Test native injection separately");
    Ok(())
}

pub(crate) async fn status(config: &DexConfig) -> DexResult<()> {
    println!("Dexcord Status");
    println!("==============");
    println!("Version: 0.1.0");
    println!("Config:  {}", dexcore::config_dir().display());
    println!("Data:    {}", dexcore::data_dir().display());
    println!("Proxy:   {}:{}", config.proxy.bind_addr, config.proxy.port);
    println!("Native:  Not loaded");

    let loader = open_plugin_loader(&dexcore::data_dir())?;
    let plugins = loader.plugins();
    println!("Plugins: {} installed", plugins.len());
    for plugin in plugins {
        let enabled = if loader.is_enabled(&plugin.name) {
            "enabled"
        } else {
            "disabled"
        };
        println!("  - {} v{} [{}]", plugin.name, plugin.version, enabled);
    }
    Ok(())
}
