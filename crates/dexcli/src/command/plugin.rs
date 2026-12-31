//! `plugin`: what the user does with installed plugins.

use clap::Subcommand;
use dexcli::{
    accept_plugin, download_client, file_hash, install_lines, new_plugin, open_plugin_loader,
    pack_plugin, permission_lines, prepare_rollback, print_updates, replace_plugin, state_word,
    uninstall_plugin, PendingUpdate, Source,
};
use dexcore::{DexError, DexResult};
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{printable, PluginManifest};
use std::path::PathBuf;

#[derive(Subcommand)]
pub(crate) enum PluginCommands {
    /// List installed plugins
    List,

    /// Accept what a plugin asks for, and switch it on
    Accept { name: String },

    /// Take back what was accepted of a plugin: it stops
    Revoke { name: String },

    /// Enable a plugin
    Enable { name: String },

    /// Disable a plugin
    Disable { name: String },

    /// Show the order plugins go in, or put the named ones first
    Order { names: Vec<String> },

    /// Start a new JavaScript plugin in a folder of its name
    New {
        folder: PathBuf,
        /// Write it in TypeScript
        #[arg(long)]
        typescript: bool,
    },

    /// Install a plugin from a folder, a .zip of one or the https address of
    /// such a .zip
    Install {
        source: String,
        /// The hash the .zip has to have; needed with an address
        #[arg(long)]
        sha256: Option<String>,
    },

    /// Replace an installed plugin with another version, from where `install`
    /// takes one. What it stored and its settings stay
    Update {
        source: String,
        /// The hash the .zip has to have; needed with an address
        #[arg(long)]
        sha256: Option<String>,
    },

    /// Go back to the version of a plugin that was last replaced
    Rollback { name: String },

    /// Write a plugin's folder to a .zip to share
    Pack {
        folder: PathBuf,
        /// The file to write; <name>-<version>.zip here if not given
        #[arg(long)]
        output: Option<PathBuf>,
    },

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

pub(crate) async fn run(command: PluginCommands) -> DexResult<()> {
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
                    println!(
                        "  {} v{} [{}] - {}",
                        plugin.name,
                        plugin.version,
                        state_word(&loader, &plugin.name),
                        plugin.description
                    );
                }
            }
        }
        PluginCommands::Accept { name } => match loader.get(&name) {
            Some(manifest) => accept(&loader, &manifest)?,
            None => println!("Plugin '{name}' not found"),
        },
        PluginCommands::Revoke { name } => {
            if loader.get(&name).is_none() && loader.granted(&name).is_none() {
                println!("Plugin '{name}' not found");
            } else if loader.revoke(&name)? {
                println!("Plugin '{name}' is off until accepted again");
            } else {
                println!("Nothing was accepted of plugin '{name}'");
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
        PluginCommands::Order { names } => {
            if !names.is_empty() {
                if let Err(e) = loader.put_first(&names) {
                    println!("Nothing changed: {e}");
                    return Ok(());
                }
            }
            for (at, plugin) in loader.in_order().iter().enumerate() {
                let state = state_word(&loader, &plugin.name);
                println!("{:>3}. {} [{state}]", at + 1, plugin.name);
            }
        }
        PluginCommands::New { folder, typescript } => {
            let name = new_plugin(&folder, typescript)?;
            println!("Created plugin '{name}' in {}", folder.display());
            println!(
                "Install it with: dexcli plugin install \"{}\"",
                folder.display()
            );
        }
        PluginCommands::Install { source, sha256 } => {
            match locate(&source, sha256.as_deref())
                .await
                .and_then(|source| source.install(&dexcore::data_dir()))
            {
                Ok(manifest) => {
                    println!("Installed plugin '{}' v{}", manifest.name, manifest.version);
                    accept(&loader, &manifest)?;
                }
                Err(e) => println!("Not installed: {e}"),
            }
        }
        PluginCommands::Update { source, sha256 } => {
            // A download is kept until the update has taken what it holds.
            let located = locate(&source, sha256.as_deref()).await;
            match located.and_then(|source| source.prepare_update(&dexcore::data_dir())) {
                Ok(Some(update)) => replace(&loader, update, true)?,
                Ok(None) => println!("Nothing to update: this is what is installed"),
                Err(e) => println!("Not updated: {e}"),
            }
        }
        PluginCommands::Rollback { name } => {
            // The user named the version to go to; nothing to confirm.
            match prepare_rollback(&dexcore::data_dir(), &name) {
                Ok(update) => replace(&loader, update, false)?,
                Err(e) => println!("Not rolled back: {e}"),
            }
        }
        PluginCommands::Pack { folder, output } => {
            let written = pack_plugin(&folder, output.as_deref())?;
            println!("Wrote {}", written.display());
            println!("SHA-256: {}", file_hash(&written)?);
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
                println!("State:       {}", state_word(&loader, &name));
                if let Some(running) = loader.accepted(&name) {
                    for refused in (plugin.optional_permissions.iter())
                        .filter(|p| !running.optional_permissions.contains(p))
                    {
                        println!("Refused:     {}", refused.name());
                    }
                }
                if let Some(loaded) = loader.get_loaded(&name) {
                    for line in install_lines(&dexcore::data_dir(), &loaded)? {
                        println!("{line}");
                    }
                }
                let values = loader.runtime_settings(&name);
                for field in loader.setting_fields(&name) {
                    let value = values.get(&field.key).map_or("", String::as_str);
                    println!(
                        "Setting:     {} = {} ({})",
                        field.key,
                        printable(value),
                        field.label
                    );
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

/// What `source`, a path or an address, names.
async fn locate(source: &str, sha256: Option<&str>) -> DexResult<Source> {
    let client = download_client()
        .build()
        .map_err(|e| DexError::config(format!("Cannot fetch plugins: {e}")))?;
    Source::locate(&dexcore::data_dir(), &client, source, sha256).await
}

/// Show what `manifest` asks for, and keep what the user says to it.
fn accept(loader: &PluginLoader, manifest: &PluginManifest) -> DexResult<()> {
    let mut answers = std::io::stdin().lock();
    accept_plugin(loader, manifest, &mut answers, &mut std::io::stdout())
}

/// Put the version that waits in place, asking on the console.
fn replace(loader: &PluginLoader, update: PendingUpdate, confirm: bool) -> DexResult<()> {
    let mut answers = std::io::stdin().lock();
    let out = &mut std::io::stdout();
    replace_plugin(loader, update, confirm, &mut answers, out)
}

/// What a script plugin asks for, and what that lets it do.
fn print_permissions(manifest: &PluginManifest) {
    for line in permission_lines(manifest) {
        println!("{line}");
    }
}
