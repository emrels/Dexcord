//! `plugin`: what the user does with installed plugins.

use clap::Subcommand;
use dexcli::{
    accept_plugin, check_plugin, download_client, file_hash, info_lines, matches_search,
    new_plugin, open_plugin_loader, pack_plugin, prepare_rollback, print_updates, replace_plugin,
    set_aside_folder, state_word, uninstall_plugin, PendingUpdate, PluginDev, Source,
};
use dexcore::{DexError, DexResult};
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{printable, PluginManifest};
use dexplugin::package;
use dexplugin::record::changed_since_install;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub(crate) enum PluginCommands {
    /// List installed plugins
    List {
        /// Show only those whose name, title or a tag holds this
        search: Option<String>,
    },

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

    /// Check a plugin's folder: its manifest, files and permissions, and, for
    /// a script, that it starts. Nothing is installed
    Check { folder: PathBuf },

    /// Keep a plugin installed from the folder you write it in: each save is
    /// checked and, if it starts, installed. Ctrl+C stops
    Dev { folder: PathBuf },

    /// Write a plugin's folder to a .zip to share
    Pack {
        folder: PathBuf,
        /// The file to write; <name>-<version>.zip here if not given
        #[arg(long)]
        output: Option<PathBuf>,
        /// Sign it with a key made by `keygen`
        #[arg(long)]
        key: Option<PathBuf>,
    },

    /// Make a key to sign your plugins with, in a new file only you should see
    Keygen { file: PathBuf },

    /// Uninstall a plugin
    Uninstall { name: String },

    /// Show plugin info
    Info { name: String },

    /// Change one of a plugin's settings; a list is given whole, as JSON
    Set {
        name: String,
        key: String,
        /// May start with `-`, as a negative number does.
        #[arg(allow_hyphen_values = true)]
        value: String,
    },

    /// Add an entry to a setting that is a list
    AddEntry {
        name: String,
        key: String,
        /// Each field of the entry, as name=value
        #[arg(required = true, allow_hyphen_values = true)]
        fields: Vec<String>,
    },

    /// Remove an entry of a setting that is a list
    RemoveEntry {
        name: String,
        key: String,
        /// Which one, as `plugin info` numbers them
        number: usize,
    },

    /// Ask GitHub whether installed plugins have newer releases
    Updates,
}

pub(crate) async fn run(command: PluginCommands) -> DexResult<()> {
    // The commands about an author's folder do not read what is installed, so
    // nothing of that comes among their lines.
    match command {
        PluginCommands::New { folder, typescript } => {
            let name = new_plugin(&folder, typescript)?;
            println!("Created plugin '{name}' in {}", folder.display());
            println!(
                "Check it with:   dexcli plugin check \"{0}\"\nInstall it with: dexcli plugin install \"{0}\"",
                folder.display()
            );
            Ok(())
        }
        PluginCommands::Check { folder } => {
            check(&folder).await;
            Ok(())
        }
        PluginCommands::Dev { folder } => {
            let dev = PluginDev::new(&dexcore::data_dir(), &folder)?;
            let mut answers = std::io::stdin().lock();
            dev.watch(&mut answers, &mut std::io::stdout()).await
        }
        PluginCommands::Keygen { file } => {
            let fingerprint = package::generate_key(&file)?;
            println!("Wrote a signing key to {}", file.display());
            println!("Keep it to yourself, and out of your plugins' folders.");
            println!("Fingerprint: {fingerprint}");
            Ok(())
        }
        PluginCommands::Pack {
            folder,
            output,
            key,
        } => {
            let written = pack_plugin(&folder, output.as_deref(), key.as_deref())?;
            println!("Wrote {}", written.display());
            if let Some(key) = &key {
                println!("Signed with the key {}", package::key_fingerprint(key)?);
            }
            println!("SHA-256: {}", file_hash(&written)?);
            Ok(())
        }
        command => installed(command).await,
    }
}

/// Print what [`check_plugin`] finds, and end with a failure if there is a
/// problem.
async fn check(folder: &Path) {
    let checked = check_plugin(folder).await;
    checked.lines.iter().for_each(|line| println!("{line}"));
    println!(
        "Problems: {}, warnings: {}",
        checked.problems, checked.warnings
    );
    if checked.problems > 0 {
        // So that a script that runs this can tell.
        std::process::exit(1);
    }
}

/// The commands about installed plugins.
async fn installed(command: PluginCommands) -> DexResult<()> {
    let loader = open_plugin_loader(&dexcore::data_dir())?;

    match command {
        PluginCommands::New { .. }
        | PluginCommands::Check { .. }
        | PluginCommands::Dev { .. }
        | PluginCommands::Keygen { .. }
        | PluginCommands::Pack { .. } => {}
        PluginCommands::List { search } => {
            let mut plugins = loader.plugins();
            plugins.sort_by(|a, b| a.name.cmp(&b.name));
            if let Some(search) = &search {
                plugins.retain(|plugin| matches_search(plugin, search));
            }
            if plugins.is_empty() {
                match search {
                    Some(search) => {
                        println!("No installed plugin matches '{}'.", printable(&search))
                    }
                    None => println!("No plugins installed."),
                }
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
                    let changed = loader
                        .get_loaded(&plugin.name)
                        .is_some_and(|loaded| changed_since_install(&dexcore::data_dir(), &loaded));
                    if changed {
                        println!("    changed since it was installed");
                    }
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
        PluginCommands::Install { source, sha256 } => {
            match locate(&source, sha256.as_deref())
                .await
                .and_then(|source| source.install(&dexcore::data_dir()))
            {
                Ok(manifest) => {
                    println!("Installed plugin '{}' v{}", manifest.name, manifest.version);
                    print_set_aside(&manifest.name);
                    accept(&loader, &manifest)?;
                }
                Err(e) => println!("Not installed: {e}"),
            }
        }
        PluginCommands::Update { source, sha256 } => {
            // A download is kept until the update has taken what it holds.
            let located = locate(&source, sha256.as_deref()).await;
            match located.and_then(|source| source.prepare_update(&dexcore::data_dir())) {
                Ok(Some(update)) => replace(&loader, update)?,
                Ok(None) => println!("Nothing to update: this is what is installed"),
                Err(e) => println!("Not updated: {e}"),
            }
        }
        PluginCommands::Rollback { name } => match prepare_rollback(&dexcore::data_dir(), &name) {
            Ok(update) => replace(&loader, update)?,
            Err(e) => println!("Not rolled back: {e}"),
        },
        PluginCommands::Uninstall { name } => {
            if uninstall_plugin(&dexcore::data_dir(), &name)? {
                println!("Uninstalled plugin '{}'", name);
            } else {
                println!("Plugin '{}' not found", name);
            }
        }
        PluginCommands::Info { name } => match info_lines(&loader, &dexcore::data_dir(), &name)? {
            Some(lines) => lines.iter().for_each(|line| println!("{line}")),
            None => println!("Plugin '{}' not found", name),
        },
        PluginCommands::Set { name, key, value } => {
            match loader.set_setting_text(&name, &key, &value) {
                Ok(()) => println!("Set '{key}' of plugin '{name}'"),
                Err(e) => println!("Failed to set '{key}' of plugin '{name}': {e}"),
            }
        }
        PluginCommands::AddEntry { name, key, fields } => {
            match loader.add_setting_entry(&name, &key, &fields) {
                Ok(()) => println!("Added an entry to '{key}' of plugin '{name}'"),
                Err(e) => println!("Failed to add to '{key}' of plugin '{name}': {e}"),
            }
        }
        PluginCommands::RemoveEntry { name, key, number } => {
            match loader.remove_setting_entry(&name, &key, number) {
                Ok(()) => println!("Removed entry {number} of '{key}' of plugin '{name}'"),
                Err(e) => println!("Failed to remove from '{key}' of plugin '{name}': {e}"),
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

/// Say where what an installed plugin did not take over was put.
fn print_set_aside(name: &str) {
    if let Some(folder) = set_aside_folder(&dexcore::data_dir(), name) {
        println!(
            "Settings or data of another plugin of this name were set aside in {}",
            folder.display()
        );
    }
}

/// Show what `manifest` asks for, and keep what the user says to it.
fn accept(loader: &PluginLoader, manifest: &PluginManifest) -> DexResult<()> {
    let mut answers = std::io::stdin().lock();
    accept_plugin(loader, manifest, &mut answers, &mut std::io::stdout())
}

/// Put the version that waits in place, asking on the console.
fn replace(loader: &PluginLoader, update: PendingUpdate) -> DexResult<()> {
    let mut answers = std::io::stdin().lock();
    replace_plugin(loader, update, &mut answers, &mut std::io::stdout())
}
