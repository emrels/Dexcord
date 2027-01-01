//! Dexcord CLI entry point.

mod command;

use clap::{Parser, Subcommand};
use command::plugin::PluginCommands;
use dexcli::{launch, run_launch};
use dexcore::{init_logging, DexConfig, DexResult};
use std::path::PathBuf;
use tracing::error;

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
    /// Make the certificate, ask to trust it and add a Start menu shortcut
    Setup,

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

        /// Also remove the certificate, the shortcut, every plugin and all
        /// settings
        #[arg(long)]
        all: bool,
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

        /// Keep the window open until Enter if Discord could not be started
        #[arg(long)]
        wait_on_error: bool,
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
        } => command::install::install(discord_path, native, &config).await,
        Commands::Setup => command::setup::set_up(&config).await,
        Commands::Uninstall { discord_path, all } => match all {
            true => command::setup::remove_all(discord_path, &config),
            false => command::install::uninstall(discord_path, &config).await,
        },
        Commands::Proxy {
            port,
            bind,
            no_plugins,
        } => command::proxy::run(port, bind, no_plugins, &config).await,
        Commands::Launch {
            discord_path,
            no_native,
            no_proxy,
            no_plugins,
            wait_on_error,
        } => {
            let launched = if no_proxy {
                launch::launch_menu_only(discord_path, &config).await
            } else {
                run_launch(discord_path, no_native, no_plugins, &config_path, &config).await
            };
            if let (Err(e), true) = (&launched, wait_on_error) {
                command::setup::show_until_enter(e);
            }
            launched
        }
        Commands::Plugin { command } => command::plugin::run(command).await,
        Commands::Check { discord_path } => command::status::check(discord_path, &config).await,
        Commands::Status => command::status::status(&config).await,
    };

    if let Err(e) = &result {
        error!("Command failed: {}", e);
    }

    result
}
