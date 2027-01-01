//! Installing a plugin from a folder, removing it, and what is told of how it
//! was installed.

use crate::plugin_update::previous_folder;

use dexcore::{DexError, DexResult};
use dexplugin::grant::Grants;
use dexplugin::manifest::{is_plugin_name, LoadedPlugin, PluginManifest};
use dexplugin::order::Order;
use dexplugin::package;
use dexplugin::record::{install_facts, InstallRecord, InstallRecords};
use dexplugin::runtime::WIT_VERSION;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The manifest of the plugin in `folder`, if it can be run.
pub(crate) fn read(folder: &Path) -> DexResult<PluginManifest> {
    let manifest = PluginManifest::load_from_dir(folder)?;
    manifest.validate()?;
    if !manifest.is_compatible(WIT_VERSION) {
        return Err(DexError::plugin(format!(
            "Plugin '{}' needs another API version or a newer Dexcord",
            manifest.name
        )));
    }
    Ok(manifest)
}

/// Copy the plugin in `source`, a folder or a `.zip` of one, under `data_dir`
/// and record what was installed. Returns the manifest of the installed copy.
/// Nothing is left of a plugin that does not install.
pub fn install_plugin(data_dir: &Path, source: &Path) -> DexResult<PluginManifest> {
    let from = std::path::absolute(source)?.display().to_string();
    install_from(data_dir, source, &from)
}

/// [`install_plugin`], recording `from` as where the plugin came from.
pub(crate) fn install_from(
    data_dir: &Path,
    source: &Path,
    from: &str,
) -> DexResult<PluginManifest> {
    if !source.is_file() {
        return install_folder(data_dir, source, from);
    }
    let staging = Staging::new(data_dir)?;
    package::unpack(source, staging.path())?;
    install_folder(data_dir, staging.path(), from)
}

/// A folder under the data directory that no plugin is loaded from, removed
/// with what is in it when dropped.
pub(crate) struct Staging(PathBuf);

impl Staging {
    pub(crate) fn new(data_dir: &Path) -> DexResult<Self> {
        // A download waits in one while what it holds is unpacked in another.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = data_dir
            .join("plugin-staging")
            .join(format!("{}-{next}", std::process::id()));
        remove_folder(&folder)?;
        std::fs::create_dir_all(&folder)?;
        Ok(Self(folder))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// Where the files of a plugin that waits are gathered.
    pub(crate) fn files(&self) -> PathBuf {
        self.0.join("files")
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(e) = remove_folder(&self.0) {
            tracing::warn!("Failed to remove {}: {e}", self.0.display());
        }
    }
}

pub(crate) fn remove_folder(folder: &Path) -> DexResult<()> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Copy `files`, each to its path under `to`.
pub(crate) fn copy_files(files: &[(String, PathBuf)], to: &Path) -> DexResult<()> {
    std::fs::create_dir_all(to)?;
    for (name, path) in files {
        let file = to.join(name);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(path, file)?;
    }
    Ok(())
}

/// Write the plugin in `folder` to a `.zip` at `out`, or in the current folder
/// under its name and version, signed with the key at `key` if one is given.
/// Returns where.
pub fn pack_plugin(folder: &Path, out: Option<&Path>, key: Option<&Path>) -> DexResult<PathBuf> {
    let manifest = read(folder)?;
    let out = match out {
        Some(out) => out.to_path_buf(),
        None => PathBuf::from(format!("{}-{}.zip", manifest.name, manifest.version)),
    };
    package::pack(folder, &manifest, &out, key)?;
    Ok(out)
}

/// [`install_from`] for a folder.
fn install_folder(data_dir: &Path, folder: &Path, from: &str) -> DexResult<PluginManifest> {
    let manifest = read(folder)?;
    let files = package::package_files(folder, &manifest)?;
    let target = data_dir.join("plugins").join(&manifest.name);
    if target.exists() {
        return Err(DexError::plugin(format!(
            "Plugin '{}' already installed. Use uninstall first.",
            manifest.name
        )));
    }
    // What is left of a plugin whose folder was deleted by hand. Another of its
    // name must not inherit what was accepted of it.
    let records = InstallRecords::new(data_dir);
    records.remove(&manifest.name)?;
    remove_folder(&previous_folder(data_dir, &manifest.name))?;
    Grants::new(&data_dir.join("plugins")).set(&manifest.name, None)?;
    Order::new(&data_dir.join("plugins")).forget(&manifest.name)?;

    let copy = || -> DexResult<PluginManifest> {
        copy_files(&files, &target)?;
        // What is recorded and shown is read from the copy: the source may
        // have changed since it was first read.
        let installed = read(&target)?;
        if installed.name != manifest.name {
            return Err(DexError::plugin("the plugin changed while it was copied"));
        }
        let mut record = InstallRecord::new(folder, &target, &installed)?;
        record.source = from.to_string();
        records.save(&installed.name, &record)?;
        Ok(installed)
    };
    let installed = copy();
    if installed.is_err() {
        if let Err(e) = std::fs::remove_dir_all(&target) {
            tracing::warn!("Failed to remove {}: {e}", target.display());
        }
    }
    installed
}

/// Remove an installed plugin's folder, and with it what it stored, the record
/// of its installation and the version kept from before; its settings stay. Returns whether there was a
/// folder.
pub fn uninstall_plugin(data_dir: &Path, name: &str) -> DexResult<bool> {
    // It names a folder to delete: nothing outside the plugins' own.
    if !is_plugin_name(name) {
        return Ok(false);
    }
    let folder = data_dir.join("plugins").join(name);
    let installed = folder.is_dir();
    if installed {
        std::fs::remove_dir_all(folder)?;
    }
    InstallRecords::new(data_dir).remove(name)?;
    remove_folder(&previous_folder(data_dir, name))?;
    Grants::new(&data_dir.join("plugins")).set(name, None)?;
    Order::new(&data_dir.join("plugins")).forget(name)?;
    Ok(installed)
}

/// What `plugin info` says of how `plugin` got here.
pub fn install_lines(data_dir: &Path, plugin: &LoadedPlugin) -> DexResult<Vec<String>> {
    let facts = install_facts(data_dir, plugin)?;
    let lines = (facts.iter()).map(|(label, value)| format!("{:13}{value}", format!("{label}:")));
    Ok(lines.collect())
}
