//! `plugin`: what the user does with installed plugins.

use clap::Subcommand;
use dexcli::{
    install_lines, install_plugin, new_plugin, open_plugin_loader, permission_warning,
    print_updates, uninstall_plugin,
};
use dexcore::DexResult;
use dexplugin::manifest::{printable, PluginManifest};
use std::path::PathBuf;

#[derive(Subcommand)]
pub(crate) enum PluginCommands {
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

            match install_plugin(&dexcore::data_dir(), &source_path) {
                Ok(manifest) => {
                    println!("Installed plugin '{}' v{}", manifest.name, manifest.version);
                    print_permissions(&manifest);
                }
                Err(e) => println!("Not installed: {e}"),
            }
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
