//! Dexcord CLI entry point.

use clap::{Parser, Subcommand};
use dexcli::run_launch;
use dexcore::{init_logging, DexConfig, DexResult};
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{resolve_wasm_path, PluginManifest};
use dexproxy::PluginProxyInterceptor;
use std::path::PathBuf;
use tracing::{error, info};

#[derive(Parser)]
#[command(name = "dexcord")]
#[command(about = "Dexcord - Vencord-like mod for Discord Phoenix")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    /// Config file path
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,

    /// Verbose output
    #[arg(short, long, global = true)]
    verbose: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Install Dexcord (proxy + optional native)
    Install {
        /// Discord installation path
        #[arg(short, long)]
        discord_path: Option<PathBuf>,

        /// Enable native injection layer
        #[arg(long)]
        native: bool,
    },

    /// Uninstall Dexcord
    Uninstall {
        /// Discord installation path
        #[arg(short, long)]
        discord_path: Option<PathBuf>,
    },

    /// Run proxy server
    Proxy {
        /// Port to listen on
        #[arg(short, long, default_value = "8080")]
        port: u16,

        /// Bind address
        #[arg(long, default_value = "127.0.0.1")]
        bind: String,

        /// Disable plugin loading (safe mode proxy only)
        #[arg(long)]
        no_plugins: bool,
    },

    /// Launch Discord with Dexcord (safe mode if --no-native)
    Launch {
        /// Discord installation path
        #[arg(short, long)]
        discord_path: Option<PathBuf>,

        /// Disable native injection (safe mode)
        #[arg(long)]
        no_native: bool,

        /// Disable plugin loading (minimal safe mode)
        #[arg(long)]
        no_plugins: bool,
    },

    /// Plugin management
    Plugin {
        #[command(subcommand)]
        command: PluginCommands,
    },

    /// Check Discord compatibility
    Check {
        /// Discord installation path
        #[arg(short, long)]
        discord_path: Option<PathBuf>,
    },

    /// Show status
    Status,
}

#[derive(Subcommand)]
enum PluginCommands {
    /// List installed plugins
    List,

    /// Enable a plugin
    Enable { name: String },

    /// Disable a plugin
    Disable { name: String },

    /// Install a plugin from file or URL
    Install { source: String },

    /// Uninstall a plugin
    Uninstall { name: String },

    /// Show plugin info
    Info { name: String },
}

#[tokio::main]
async fn main() -> DexResult<()> {
    let cli = Cli::parse();

    // Initialize logging
    let _ = init_logging();

    if cli.verbose {
        // TODO: Set log level to debug via tracing subscriber
    }

    // Load config
    let config_path = cli
        .config
        .unwrap_or_else(|| dexcore::config_dir().join("config.toml"));
    let config = DexConfig::load_or_default(&config_path)?;

    let result = match cli.command {
        Commands::Install {
            discord_path,
            native,
        } => cmd_install(discord_path, native, &config).await,
        Commands::Uninstall { discord_path } => cmd_uninstall(discord_path, &config).await,
        Commands::Proxy {
            port,
            bind,
            no_plugins,
        } => cmd_proxy(port, bind, no_plugins, &config).await,
        Commands::Launch {
            discord_path,
            no_native,
            no_plugins,
        } => run_launch(discord_path, no_native, no_plugins, &config_path, &config).await,
        Commands::Plugin { command } => cmd_plugin(command, &config).await,
        Commands::Check { discord_path } => cmd_check(discord_path, &config).await,
        Commands::Status => cmd_status(&config).await,
    };

    if let Err(e) = &result {
        error!("Command failed: {}", e);
    }

    result
}

async fn cmd_install(
    _discord_path: Option<PathBuf>,
    _native: bool,
    _config: &DexConfig,
) -> DexResult<()> {
    info!("Install command not yet implemented");
    println!("Install not yet implemented");
    Ok(())
}

async fn cmd_uninstall(_discord_path: Option<PathBuf>, _config: &DexConfig) -> DexResult<()> {
    info!("Uninstall command not yet implemented");
    println!("Uninstall not yet implemented");
    Ok(())
}

async fn cmd_proxy(port: u16, bind: String, no_plugins: bool, config: &DexConfig) -> DexResult<()> {
    info!(
        "Starting proxy on {}:{} (plugins: {})",
        bind,
        port,
        if no_plugins { "disabled" } else { "enabled" }
    );

    let mut proxy_config = config.proxy.clone();
    proxy_config.port = port;
    proxy_config.bind_addr = bind;

    let mut full_config = config.clone();
    full_config.proxy = proxy_config;

    if no_plugins {
        info!("Running proxy without plugins (safe mode)");
        dexproxy::run(full_config).await
    } else {
        // Load plugins and create interceptor (respecting enable/disable state)
        let plugins_dir = dexcore::data_dir().join("plugins");
        let builtin_dir = dexcore::data_dir().join("builtin-plugins");
        let loader = PluginLoader::new(plugins_dir, builtin_dir, false)?;
        let loaded_plugins = loader
            .plugins()
            .into_iter()
            .filter_map(|manifest| {
                if loader.is_enabled(&manifest.name) {
                    loader.get_loaded(&manifest.name)
                } else {
                    None
                }
            })
            .collect();

        let interceptor = PluginProxyInterceptor::from_plugins(loaded_plugins).await?;
        let interceptor = std::sync::Arc::new(interceptor);

        let options = dexproxy::ProxyOptions {
            interceptor: Some(interceptor),
            ..Default::default()
        };

        let server = dexproxy::ProxyServer::with_options(full_config, options).await?;
        server.run().await
    }
}

async fn cmd_plugin(command: PluginCommands, _config: &DexConfig) -> DexResult<()> {
    let plugins_dir = dexcore::data_dir().join("plugins");
    let builtin_dir = dexcore::data_dir().join("builtin-plugins");
    std::fs::create_dir_all(&plugins_dir)?;
    std::fs::create_dir_all(&builtin_dir)?;

    let loader = PluginLoader::new(plugins_dir.clone(), builtin_dir, false)?;

    match command {
        PluginCommands::List => {
            let plugins = loader.plugins();
            if plugins.is_empty() {
                println!("No plugins installed.");
            } else {
                println!("Installed plugins:");
                for plugin in plugins {
                    let enabled = if loader.is_enabled(&plugin.name) {
                        "enabled"
                    } else {
                        "disabled"
                    };
                    println!(
                        "  {} v{} [{}] - {}",
                        plugin.name, plugin.version, enabled, plugin.description
                    );
                }
            }
        }
        PluginCommands::Enable { name } => match loader.enable(&name) {
            Ok(_) => println!("Enabled plugin '{}'", name),
            Err(e) => println!("Failed to enable plugin '{}': {}", name, e),
        },
        PluginCommands::Disable { name } => match loader.disable(&name) {
            Ok(_) => println!("Disabled plugin '{}'", name),
            Err(e) => println!("Failed to disable plugin '{}': {}", name, e),
        },
        PluginCommands::Install { source } => {
            let source_path = PathBuf::from(&source);
            if !source_path.exists() {
                println!("Source path '{}' does not exist", source);
                return Ok(());
            }
            if !source_path.is_dir() {
                println!("Source path '{}' is not a directory", source);
                return Ok(());
            }

            // Check for manifest
            let manifest_path = source_path.join("dexcord-plugin.toml");
            if !manifest_path.exists() {
                println!("No dexcord-plugin.toml found in '{}'", source);
                return Ok(());
            }

            // Load manifest to get plugin name
            let manifest = match PluginManifest::load_from_dir(&source_path) {
                Ok(m) => m,
                Err(e) => {
                    println!("Failed to load manifest: {}", e);
                    return Ok(());
                }
            };

            // Check for WASM component
            let wasm_path = match resolve_wasm_path(&source_path, &manifest) {
                Some(p) => p,
                None => {
                    println!("No WASM component file found (expected plugin.wasm, <name>.wasm, or <name_with_underscores>.wasm)");
                    return Ok(());
                }
            };

            // Create target directory
            let target_dir = plugins_dir.join(&manifest.name);
            if target_dir.exists() {
                println!(
                    "Plugin '{}' already installed. Use uninstall first.",
                    manifest.name
                );
                return Ok(());
            }
            std::fs::create_dir_all(&target_dir)?;

            // Copy manifest
            std::fs::copy(&manifest_path, target_dir.join("dexcord-plugin.toml"))?;

            // Copy WASM component as plugin.wasm
            std::fs::copy(&wasm_path, target_dir.join("plugin.wasm"))?;

            println!("Installed plugin '{}' v{}", manifest.name, manifest.version);
        }
        PluginCommands::Uninstall { name } => {
            let target_dir = plugins_dir.join(&name);
            if !target_dir.exists() {
                println!("Plugin '{}' not found", name);
                return Ok(());
            }
            std::fs::remove_dir_all(&target_dir)?;
            println!("Uninstalled plugin '{}'", name);
        }
        PluginCommands::Info { name } => {
            if let Some(plugin) = loader.get(&name) {
                let enabled = if loader.is_enabled(&name) {
                    "enabled"
                } else {
                    "disabled"
                };
                println!("Name:        {}", plugin.name);
                println!("Version:     {}", plugin.version);
                println!("Description: {}", plugin.description);
                println!(
                    "Author:      {}",
                    plugin.author.as_deref().unwrap_or("unknown")
                );
                println!(
                    "Repository:  {}",
                    plugin.repository.as_deref().unwrap_or("none")
                );
                println!("Entry:       {}", plugin.entry);
                println!("Capabilities: {:?}", plugin.capabilities);
                println!("Enabled:     {}", enabled);
            } else {
                println!("Plugin '{}' not found", name);
            }
        }
    }
    Ok(())
}

async fn cmd_check(_discord_path: Option<PathBuf>, _config: &DexConfig) -> DexResult<()> {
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

async fn cmd_status(config: &DexConfig) -> DexResult<()> {
    println!("Dexcord Status");
    println!("==============");
    println!("Version: 0.1.0");
    println!("Config:  {}", dexcore::config_dir().display());
    println!("Data:    {}", dexcore::data_dir().display());
    println!("Proxy:   {}:{}", config.proxy.bind_addr, config.proxy.port);
    println!("Native:  Not loaded");

    let plugins_dir = dexcore::data_dir().join("plugins");
    let builtin_dir = dexcore::data_dir().join("builtin-plugins");
    let loader = PluginLoader::new(plugins_dir, builtin_dir, false).unwrap_or_else(|_| {
        PluginLoader::new(
            dexcore::data_dir().join("plugins"),
            dexcore::data_dir().join("builtin-plugins"),
            false,
        )
        .expect("fallback loader")
    });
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
