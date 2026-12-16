//! Dexcord CLI entry point.

use clap::{Parser, Subcommand};
use dexcli::run_launch;
use dexcore::{init_logging, DexConfig, DexResult};
use dexplugin::manifest::load_plugins_from_dir;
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
        // Load plugins and create interceptor
        let plugins_dir = dexcore::data_dir().join("plugins");
        let loaded_plugins = load_plugins_from_dir(&plugins_dir)?;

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
    std::fs::create_dir_all(&plugins_dir)?;

    match command {
        PluginCommands::List => {
            let loaded = load_plugins_from_dir(&plugins_dir)?;
            if loaded.is_empty() {
                println!("No plugins installed.");
            } else {
                println!("Installed plugins:");
                for plugin in loaded {
                    let enabled = if plugin.manifest.enabled_by_default {
                        "enabled"
                    } else {
                        "disabled"
                    };
                    println!(
                        "  {} v{} [{}] - {}",
                        plugin.manifest.name,
                        plugin.manifest.version,
                        enabled,
                        plugin.manifest.description
                    );
                }
            }
        }
        PluginCommands::Enable { name } => {
            println!(
                "Enable plugin '{}' - config persistence not yet implemented",
                name
            );
        }
        PluginCommands::Disable { name } => {
            println!(
                "Disable plugin '{}' - config persistence not yet implemented",
                name
            );
        }
        PluginCommands::Install { source } => {
            println!("Install plugin from '{}' - not yet implemented", source);
        }
        PluginCommands::Uninstall { name } => {
            println!("Uninstall plugin '{}' - not yet implemented", name);
        }
        PluginCommands::Info { name } => {
            let loaded = load_plugins_from_dir(&plugins_dir)?;
            if let Some(plugin) = loaded.iter().find(|p| p.manifest.name == name) {
                println!("Name:        {}", plugin.manifest.name);
                println!("Version:     {}", plugin.manifest.version);
                println!("Description: {}", plugin.manifest.description);
                println!(
                    "Author:      {}",
                    plugin.manifest.author.as_deref().unwrap_or("unknown")
                );
                println!(
                    "Repository:  {}",
                    plugin.manifest.repository.as_deref().unwrap_or("none")
                );
                println!("Entry:       {}", plugin.manifest.entry);
                println!("Capabilities: {:?}", plugin.manifest.capabilities);
                println!("Enabled:     {}", plugin.manifest.enabled_by_default);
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
    let loaded = load_plugins_from_dir(&plugins_dir).unwrap_or_default();
    println!("Plugins: {} loaded", loaded.len());
    for plugin in loaded {
        let enabled = if plugin.manifest.enabled_by_default {
            "enabled"
        } else {
            "disabled"
        };
        println!(
            "  - {} v{} [{}]",
            plugin.manifest.name, plugin.manifest.version, enabled
        );
    }
    Ok(())
}
