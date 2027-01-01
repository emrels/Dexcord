//! `plugin check`: what an author can find out about a plugin's folder before
//! sharing it.

use crate::plugin_install::read;
use dexcore::{DexError, DexResult};
use dexplugin::manifest::{printable, LoadedPlugin, PluginManifest};
use dexplugin::package::{self, MAX_ARCHIVE_BYTES};
use dexplugin::permission::{allows, warnings, Permission};
use dexplugin::runtime::{script_engine_path, PluginRuntime, RuntimeOptions};
use dexplugin::usage::used_permissions;
use std::path::Path;

/// What `plugin check` prints, and how much of it stands in the way.
pub struct Checked {
    pub lines: Vec<String>,
    /// Things that keep the plugin from being installed or from starting.
    pub problems: usize,
    pub warnings: usize,
}

impl Checked {
    fn say(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    fn problem(&mut self, error: &DexError) {
        self.problems += 1;
        // An error of several lines, as one in a TOML file, keeps them.
        for (at, line) in error.to_string().lines().enumerate() {
            let label = if at == 0 { "Problem: " } else { "  " };
            self.say(format!("{label}{}", printable(line)));
        }
    }

    fn warn(&mut self, what: impl AsRef<str>) {
        self.warnings += 1;
        self.say(format!("Warning: {}", what.as_ref()));
    }
}

/// Check the plugin in `folder`. A script is started in the sandbox, with what
/// it asks for allowed, its settings at their defaults and storage that is
/// forgotten; nothing is installed.
pub async fn check_plugin(folder: &Path) -> Checked {
    let mut checked = Checked {
        lines: Vec::new(),
        problems: 0,
        warnings: 0,
    };
    let manifest = match read(folder) {
        Ok(manifest) => manifest,
        Err(e) => {
            checked.problem(&e);
            return checked;
        }
    };
    checked.say(format!(
        "Checking {} v{}",
        printable(&manifest.name),
        printable(&manifest.version)
    ));
    if let Err(e) = list_files(&mut checked, folder, &manifest) {
        checked.problem(&e);
        return checked;
    }
    let plugin = match LoadedPlugin::read(folder, manifest) {
        Ok(plugin) => plugin,
        Err(e) => {
            checked.problem(&e);
            return checked;
        }
    };
    if plugin.manifest.main.is_some() {
        start(&mut checked, &plugin).await;
        permissions(&mut checked, &plugin);
    } else {
        checked.say("Starts: not tried, a compiled component");
    }
    for warning in warnings(&plugin.manifest.held()) {
        checked.warn(format!("the user is warned that {warning}"));
    }
    if !folder.join("README.md").is_file() {
        checked.warn("no README.md: say what the plugin does");
    }
    let licensed = plugin.manifest.about.license.is_some()
        || ["LICENSE", "LICENSE.md", "LICENSE.txt"]
            .iter()
            .any(|file| folder.join(file).is_file());
    if !licensed {
        checked.warn("no LICENSE: say what others may do with it");
    }
    checked
}

/// The files `install` and `pack` take, and whether they are few and small
/// enough.
fn list_files(checked: &mut Checked, folder: &Path, manifest: &PluginManifest) -> DexResult<()> {
    let files = package::package_files(folder, manifest)?;
    let mut bytes = 0;
    for (_, path) in &files {
        bytes += std::fs::metadata(path)?.len();
    }
    checked.say(format!(
        "Files that install and pack take ({}, {:.1} KiB):",
        files.len(),
        bytes as f64 / 1024.0
    ));
    for (name, _) in &files {
        checked.say(format!("  {}", printable(name)));
    }
    // One that no longer fits is refused by install.
    if let Some(key) = package::signer(&files)? {
        let key = package::fingerprint(&key);
        checked.say(format!("Signed with the key {key}"));
    }
    if bytes > MAX_ARCHIVE_BYTES {
        return Err(DexError::plugin(format!(
            "the plugin is over {} MiB",
            MAX_ARCHIVE_BYTES >> 20
        )));
    }
    Ok(())
}

/// Run the script's top level, as the proxy does when it loads it.
async fn start(checked: &mut Checked, plugin: &LoadedPlugin) {
    let engine = script_engine_path();
    if !engine.is_file() {
        checked.warn(format!(
            "not started: no script engine at {} (dev/build-js.ps1 builds it)",
            engine.display()
        ));
        return;
    }
    // Nothing private is in reach here, so a failure can be said in full.
    let options = RuntimeOptions {
        for_author: true,
        ..RuntimeOptions::default()
    };
    let started = match PluginRuntime::with_options(options) {
        Ok(runtime) => runtime.instantiate(plugin).await,
        Err(e) => Err(e),
    };
    match started {
        Ok(running) => {
            checked.say("Starts: yes");
            // Each line is marked, so that none passes for one of the report.
            for line in running.kept_log().iter().flat_map(|entry| entry.lines()) {
                checked.say(format!("Log: {}", printable(line)));
            }
        }
        // What wasmtime says of this is of no use to an author.
        Err(e) if e.to_string().contains("all fuel consumed") => {
            checked.problem(&DexError::plugin(
                "the script did not finish starting: it used up its instruction budget, \
                 as a loop without an end does",
            ));
        }
        Err(e) => checked.problem(&e),
    }
}

/// Compare what the manifest asks for with what the code appears to use.
fn permissions(checked: &mut Checked, plugin: &LoadedPlugin) {
    let sources: Vec<_> = (std::iter::once(&plugin.code).chain(plugin.modules.values()))
        .map(|source| String::from_utf8_lossy(source))
        .collect();
    let used = used_permissions(sources.iter().map(|source| source.as_ref()));
    let held = plugin.manifest.held();
    for &permission in &used {
        if !allows(&held, permission) {
            checked.warn(format!(
                "the code seems to use {0}, which the manifest does not ask for",
                permission.name()
            ));
        }
    }
    for &asked in &held {
        let needed: Vec<_> = (used.iter().copied())
            .filter(|&permission| asked.includes(permission))
            .collect();
        if needed.is_empty() {
            checked.warn(format!(
                "{} is asked for, but the code does not seem to use it",
                asked.name()
            ));
        } else if asked == Permission::Messages && needed == [Permission::MessagesRead] {
            checked.warn("messages is asked for, but messages.read seems to be enough");
        }
    }
}
