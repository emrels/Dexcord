//! Plugin discovery shared by the CLI commands.

use dexcore::DexResult;
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::LoadedPlugin;
use std::collections::HashMap;
use std::path::Path;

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

/// Loaded plugins the user has left enabled, ordered by name.
pub fn enabled_plugins(loader: &PluginLoader) -> Vec<LoadedPlugin> {
    let mut plugins: Vec<LoadedPlugin> = loader
        .plugins()
        .iter()
        .filter(|manifest| loader.is_enabled(&manifest.name))
        .filter_map(|manifest| loader.get_loaded(&manifest.name))
        .collect();
    plugins.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    plugins
}

/// The enabled plugins, each with the settings it is to read.
pub fn configured_plugins(loader: &PluginLoader) -> Vec<(LoadedPlugin, HashMap<String, String>)> {
    enabled_plugins(loader)
        .into_iter()
        .map(|plugin| {
            let settings = loader.runtime_settings(&plugin.manifest.name);
            (plugin, settings)
        })
        .collect()
}
