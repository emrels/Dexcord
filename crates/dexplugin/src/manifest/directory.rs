//! Plugins as folders: reading them and finding their code.

use super::PluginManifest;
use dexcore::DexResult;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Loaded plugin with metadata.
#[derive(Debug, Clone)]
pub struct LoadedPlugin {
    pub manifest: PluginManifest,
    pub path: PathBuf,
    /// The component, or the source of a script plugin.
    pub code: Vec<u8>,
    /// The script files that one can import, by their path in the folder.
    pub modules: BTreeMap<String, Vec<u8>>,
    pub enabled: bool,
    pub instance_id: Uuid,
}

/// Load all valid plugins from a directory.
///
/// Scans the directory for subdirectories containing `dexcord-plugin.toml`,
/// validates them, reads the WASM component file, and returns a list of
/// `LoadedPlugin` instances ready for instantiation.
///
/// Plugins that fail validation, have missing WASM files, or are incompatible
/// with the current WIT version are skipped with a warning log.
pub fn load_plugins_from_dir(dir: &Path) -> DexResult<Vec<LoadedPlugin>> {
    let mut loaded_plugins = Vec::new();

    if !dir.exists() {
        return Ok(loaded_plugins);
    }

    use crate::runtime::WIT_VERSION;

    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();

        if !path.is_dir() {
            continue;
        }

        match PluginManifest::load_from_dir(&path) {
            Ok(manifest) => {
                if let Err(e) = manifest.validate() {
                    tracing::warn!("Invalid plugin manifest in {}: {e}", path.display());
                    continue;
                }
                if !manifest.is_compatible(WIT_VERSION) {
                    tracing::warn!(
                        "Plugin {} incompatible with API version {}",
                        manifest.name,
                        WIT_VERSION
                    );
                    continue;
                }
                let code_path = match resolve_code_path(&path, &manifest) {
                    Some(p) => p,
                    None => {
                        tracing::warn!(
                            "No code found for plugin {} in {}",
                            manifest.name,
                            path.display()
                        );
                        continue;
                    }
                };

                let code = match std::fs::read(&code_path) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        tracing::warn!("Failed to read plugin {}: {}", manifest.name, e);
                        continue;
                    }
                };

                let modules = match crate::package::modules(&path, &manifest) {
                    Ok(modules) => modules,
                    Err(e) => {
                        tracing::warn!("Failed to read plugin {}: {}", manifest.name, e);
                        continue;
                    }
                };

                let loaded = LoadedPlugin {
                    manifest,
                    path,
                    code,
                    modules,
                    enabled: true, // Default to enabled for direct loading
                    instance_id: Uuid::new_v4(),
                };

                loaded_plugins.push(loaded);
            }
            Err(e) => {
                tracing::warn!(
                    "Failed to load plugin manifest from {}: {}",
                    path.display(),
                    e
                );
            }
        }
    }

    Ok(loaded_plugins)
}

/// The file a plugin's code is in: its script, or its component.
pub fn resolve_code_path(dir: &Path, manifest: &PluginManifest) -> Option<PathBuf> {
    if let Some(main) = &manifest.main {
        // By its very name, and no link: Windows would also open `Main.js` for
        // `main.js`, which would then be one file taken for two.
        return (std::fs::read_dir(dir).ok()?.flatten())
            .find(|entry| {
                entry.file_name() == main.as_str()
                    && entry.file_type().is_ok_and(|kind| kind.is_file())
            })
            .map(|entry| entry.path());
    }
    let mut candidates = Vec::new();
    if let Some(name) = &manifest.wasm_file {
        candidates.push(dir.join(name));
    }
    candidates.push(dir.join("plugin.wasm"));
    candidates.push(dir.join(format!("{}.wasm", manifest.name)));
    let underscored = manifest.name.replace('-', "_");
    if underscored != manifest.name {
        candidates.push(dir.join(format!("{underscored}.wasm")));
    }

    candidates.into_iter().find(|path| path.is_file())
}
