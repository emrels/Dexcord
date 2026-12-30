//! `plugin`: what the user does with installed plugins.

use clap::Subcommand;
use dexcli::{
    install_lines, new_plugin, open_plugin_loader, permission_warning, print_updates,
    uninstall_plugin,
};
use dexcore::DexResult;
use dexplugin::manifest::{printable, resolve_code_path, PluginManifest};
use dexplugin::record::{InstallRecord, InstallRecords};
use dexplugin::runtime::WIT_VERSION;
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
            if !manifest.is_compatible(WIT_VERSION) {
                println!(
                    "Plugin '{}' needs another API version or a newer Dexcord; not installed",
                    manifest.name
                );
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

            let record = InstallRecord::new(&source_path, &target_dir, &manifest)?;
            InstallRecords::new(&dexcore::data_dir()).save(&manifest.name, &record)?;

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
                for line in install_lines(&dexcore::data_dir(), &plugin)? {
                    println!("{line}");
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
