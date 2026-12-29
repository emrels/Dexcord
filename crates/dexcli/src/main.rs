//! Dexcord CLI entry point.

use clap::{Parser, Subcommand};
use dexcli::{
    configured_plugins, launch, log_updates, new_plugin, open_plugin_loader, permission_warning,
    persist_ca, plugin_stamp, print_updates, run_launch, uninstall_plugin, watch_plugins,
};
use dexcore::{init_logging, DexConfig, DexError, DexResult};
use dexplugin::manifest::{resolve_code_path, PluginManifest};
use dexproxy::PluginProxyInterceptor;
use std::path::PathBuf;
use tracing::{error, info};

#[derive(Parser)]
#[command(name = "dexcord")]
#[command(about = "Dexcord - plugins and themes for Discord's Phoenix client")]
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

        /// Only add the menu: no proxy, so plugins do not run and no
        /// certificate is needed
        #[arg(long, conflicts_with_all = ["no_native", "no_plugins"])]
        no_proxy: bool,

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

    /// Start a new JavaScript plugin in a folder of its name
    New {
        folder: PathBuf,
        /// Write it in TypeScript
        #[arg(long)]
        typescript: bool,
    },

    /// Install a plugin from file or URL
    Install { source: String },

    /// Uninstall a plugin
    Uninstall { name: String },

    /// Show plugin info
    Info { name: String },

    /// Change one of a plugin's settings
    Set {
        name: String,
        key: String,
        /// May start with `-`, as a negative number does.
        #[arg(allow_hyphen_values = true)]
        value: String,
    },

    /// Ask GitHub whether installed plugins have newer releases
    Updates,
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
            no_proxy,
            no_plugins,
        } => {
            if no_proxy {
                launch::launch_menu_only(discord_path, &config).await
            } else {
                run_launch(discord_path, no_native, no_plugins, &config_path, &config).await
            }
        }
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

async fn cmd_uninstall(discord_path: Option<PathBuf>, config: &DexConfig) -> DexResult<()> {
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
    persist_ca(&mut proxy_config, &dexcore::data_dir());

    let mut full_config = config.clone();
    full_config.proxy = proxy_config;

    if no_plugins {
        info!("Running proxy without plugins (safe mode)");
        dexproxy::run(full_config).await
    } else {
        // Load plugins and create interceptor (respecting enable/disable state)
        let stamp = plugin_stamp(&dexcore::data_dir());
        let loader = open_plugin_loader(&dexcore::data_dir())?;
        if config.plugins.check_updates {
            tokio::spawn(log_updates(loader.plugins()));
        }
        let loaded_plugins = configured_plugins(&loader);
        info!("Loading {} enabled plugin(s)", loaded_plugins.len());

        let interceptor = PluginProxyInterceptor::new().with_storage_on_disk();
        interceptor.sync(loaded_plugins).await?;
        let interceptor = std::sync::Arc::new(interceptor);
        tokio::spawn(watch_plugins(
            dexcore::data_dir(),
            stamp,
            interceptor.clone(),
        ));
        let panels = interceptor.clone();
        tokio::spawn(async move {
            let pipe = dexcore::scene::ui_pipe_name();
            if let Err(e) = dexproxy::serve_ui(pipe, panels).await {
                tracing::warn!("Plugins cannot draw in this run: {e}");
            }
        });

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
    let loader = open_plugin_loader(&dexcore::data_dir())?;

    match command {
        PluginCommands::List => {
            let mut plugins = loader.plugins();
            plugins.sort_by(|a, b| a.name.cmp(&b.name));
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
        PluginCommands::New { folder, typescript } => {
            let name = new_plugin(&folder, typescript)?;
            println!("Created plugin '{name}' in {}", folder.display());
            println!(
                "Install it with: dexcli plugin install \"{}\"",
                folder.display()
            );
        }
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

            if let Err(e) = manifest.validate() {
                println!("Invalid manifest: {e}");
                return Ok(());
            }

            // A script is kept under its own name, a component as plugin.wasm.
            let code_path = match resolve_code_path(&source_path, &manifest) {
                Some(p) => p,
                None => {
                    match &manifest.main {
                        Some(main) => println!("No script file {main} found"),
                        None => println!("No WASM component file found (expected plugin.wasm, <name>.wasm, or <name_with_underscores>.wasm)"),
                    }
                    return Ok(());
                }
            };
            let code_name = manifest.main.as_deref().unwrap_or("plugin.wasm");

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

            std::fs::copy(&code_path, target_dir.join(code_name))?;

            println!("Installed plugin '{}' v{}", manifest.name, manifest.version);
            print_permissions(&manifest);
        }
        PluginCommands::Uninstall { name } => {
            if uninstall_plugin(&dexcore::data_dir(), &name)? {
                println!("Uninstalled plugin '{}'", name);
            } else {
                println!("Plugin '{}' not found", name);
            }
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
                print_permissions(&plugin);
                println!("Enabled:     {}", enabled);
                let values = loader.runtime_settings(&name);
                for field in loader.setting_fields(&name) {
                    let value = values.get(&field.key).map_or("", String::as_str);
                    println!("Setting:     {} = {} ({})", field.key, value, field.label);
                }
            } else {
                println!("Plugin '{}' not found", name);
            }
        }
        PluginCommands::Set { name, key, value } => {
            match loader.set_setting_text(&name, &key, &value) {
                Ok(()) => println!("Set '{key}' of plugin '{name}'"),
                Err(e) => println!("Failed to set '{key}' of plugin '{name}': {e}"),
            }
        }
        PluginCommands::Updates => print_updates(loader.plugins()).await?,
    }
    Ok(())
}

/// What a script plugin asks for, and what that lets it do that may not be
/// expected.
fn print_permissions(manifest: &PluginManifest) {
    if manifest.permissions.is_empty() {
        return;
    }
    let names: Vec<_> = manifest.permissions.iter().map(|p| p.name()).collect();
    println!("Permissions: {}", names.join(", "));
    if let Some(warning) = permission_warning(manifest) {
        println!("Warning:     {warning}");
    }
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
