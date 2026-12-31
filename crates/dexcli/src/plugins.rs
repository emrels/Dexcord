//! Plugin discovery shared by the CLI commands.

use dexcore::{DexError, DexResult};
use dexplugin::api::SCRIPT_API;
use dexplugin::capability::{Permission, RiskLevel};
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{is_plugin_name, LoadedPlugin, PluginManifest, API_DEFINITION};
use dexplugin::permission::{self, PERMISSIONS};
use dexplugin::record::changed_since_install;
use std::collections::HashMap;
use std::path::Path;

/// Write a new script plugin into `folder`, which must not exist yet and whose
/// name becomes the plugin's, in TypeScript if `typed`. Returns that name.
pub fn new_plugin(folder: &Path, typed: bool) -> DexResult<String> {
    let name = folder.file_name().and_then(|name| name.to_str());
    let Some(name) = name.filter(|name| is_plugin_name(name)) else {
        return Err(DexError::plugin(
            "a plugin's folder is named with letters, digits, - and _",
        ));
    };
    if folder.exists() {
        return Err(DexError::plugin(format!(
            "'{}' already exists",
            folder.display()
        )));
    }
    // For an editor to check the plugin with; neither is installed.
    let (main, code, config, checked) = if typed {
        (
            "main.ts",
            include_str!("template/main.ts"),
            "tsconfig.json",
            include_str!("template/tsconfig.json"),
        )
    } else {
        (
            "main.js",
            include_str!("template/main.js"),
            "jsconfig.json",
            include_str!("template/jsconfig.json"),
        )
    };
    let manifest = format!(
        "name = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"What this plugin does\"\n\
         main = \"{main}\"\napi = {SCRIPT_API}\npermissions = [\"interface\"]\n\n\
         [reasons]\ninterface = \"To show its button in the title bar\"\n"
    );
    std::fs::create_dir_all(folder)?;
    for (file, content) in [
        ("dexcord-plugin.toml", manifest.as_str()),
        (main, code),
        ("dexcord.d.ts", API_DEFINITION),
        (config, checked),
    ] {
        std::fs::write(folder.join(file), content)?;
    }
    Ok(name.to_string())
}

/// What `plugin install` and `plugin info` say of what a script plugin asks
/// for: each permission with its risk, the riskiest first, then the warnings.
pub fn permission_lines(manifest: &PluginManifest) -> Vec<String> {
    let held = manifest.held();
    let mut lines = Vec::new();
    for entry in PERMISSIONS
        .iter()
        .filter(|entry| held.contains(&entry.permission))
    {
        let risk = match entry.risk {
            RiskLevel::Low => "low",
            RiskLevel::Medium => "medium",
            RiskLevel::High => "high",
            RiskLevel::Critical => "critical",
        };
        let optional = match manifest.optional_permissions.contains(&entry.permission) {
            true => ", optional",
            false => "",
        };
        lines.push(format!(
            "Permission:  {} ({risk}{optional}): this plugin can {}",
            entry.name, entry.tells
        ));
        if let Some(reason) = manifest.reasons.get(entry.name) {
            lines.push(format!("             its author says: {reason}"));
        }
    }
    let warned = permission::warnings(&held);
    lines.extend(warned.into_iter().map(|why| format!("Warning:     {why}")));
    lines
}

/// Open the plugin directories under `data_dir` and load every installed plugin.
pub fn open_plugin_loader(data_dir: &Path) -> DexResult<PluginLoader> {
    let loader = PluginLoader::new(
        data_dir.join("plugins"),
        data_dir.join("builtin-plugins"),
        false,
    )?
    .with_settings_dir(data_dir.join("plugin-settings"));
    loader.load_all()?;
    Ok(loader)
}

/// Plugins that are to run: switched on and accepted, in the user's order.
pub fn enabled_plugins(loader: &PluginLoader) -> Vec<LoadedPlugin> {
    (loader.in_order().iter())
        .filter_map(|manifest| loader.runnable(&manifest.name))
        .collect()
}

/// The word `plugin list` and `status` use for a plugin.
pub fn state_word(loader: &PluginLoader, name: &str) -> &'static str {
    if loader.accepted(name).is_none() {
        "not accepted"
    } else if loader.is_enabled(name) {
        "enabled"
    } else {
        "disabled"
    }
}

/// What the user grants each installed plugin, switched on or not.
pub fn granted_permissions(loader: &PluginLoader) -> HashMap<String, Vec<Permission>> {
    let installed = loader.plugins().into_iter();
    installed
        .filter_map(|manifest| {
            let grant = loader.granted(&manifest.name)?;
            Some((manifest.name, grant.permissions))
        })
        .collect()
}

/// The enabled plugins, each with the settings it is to read.
pub fn configured_plugins(loader: &PluginLoader) -> Vec<(LoadedPlugin, HashMap<String, String>)> {
    for manifest in loader.plugins() {
        if loader.accepted(&manifest.name).is_none() {
            let name = &manifest.name;
            tracing::info!("Plugin {name} is off until accepted: dexcli plugin accept {name}");
        }
    }
    let data_dir = loader.plugins_dir().parent();
    enabled_plugins(loader)
        .into_iter()
        .map(|plugin| {
            if data_dir.is_some_and(|data| changed_since_install(data, &plugin)) {
                let name = &plugin.manifest.name;
                tracing::warn!("Plugin {name} has changed since it was installed");
            }
            let settings = loader.runtime_settings(&plugin.manifest.name);
            (plugin, settings)
        })
        .collect()
}
