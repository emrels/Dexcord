//! Dexcord CLI entry point.

mod command;

use clap::{Parser, Subcommand};
use command::plugin::PluginCommands;
use dexcli::{launch, run_launch, show_error};
use dexcore::{init_logging, DexConfig, DexResult};
use std::path::{Path, PathBuf};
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

        /// Say in a window why Discord could not be started
        #[arg(long)]
        show_errors: bool,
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

    let config_path = cli
        .config
        .unwrap_or_else(|| dexcore::config_dir().join("config.toml"));
    // The shortcut's window is not looked at.
    let shown = matches!(
        cli.command,
        Commands::Launch {
            show_errors: true,
            ..
        }
    );
    let result = match DexConfig::load_or_default(&config_path) {
        Ok(config) => run(cli.command, &config_path, &config).await,
        Err(e) => Err(e),
    };

    if let Err(e) = &result {
        error!("Command failed: {}", e);
        if shown {
            show_error(e);
        }
    }

    result
}

async fn run(command: Commands, config_path: &Path, config: &DexConfig) -> DexResult<()> {
    match command {
        Commands::Install {
            discord_path,
            native,
        } => command::install::install(discord_path, native, config).await,
        Commands::Setup => command::setup::set_up(config).await,
        Commands::Uninstall { discord_path, all } => match all {
            true => command::setup::remove_all(discord_path, config),
            false => command::install::uninstall(discord_path, config).await,
        },
        Commands::Proxy {
            port,
            bind,
            no_plugins,
        } => command::proxy::run(port, bind, no_plugins, config).await,
        Commands::Launch {
            discord_path,
            no_native,
            no_proxy,
            no_plugins,
            show_errors: _,
        } => {
            if no_proxy {
                launch::launch_menu_only(discord_path, config_path, config).await
            } else {
                run_launch(discord_path, no_native, no_plugins, config_path, config).await
            }
        }
        Commands::Plugin { command } => command::plugin::run(command).await,
        Commands::Check { discord_path } => command::status::check(discord_path, config).await,
        Commands::Status => command::status::status(config).await,
    }
}
