//! Replacing an installed plugin with another version of it, and going back to
//! the one that was replaced. The plugin's folder stays where it is. What it
//! stored moves only when the new one may be another plugin.

mod differences;
mod files;
mod holdings;
mod replace;

use crate::plugin_identity::{same_plugin, Moves};
use crate::plugin_install::{copy_files, read, Staging};
use dexcore::{DexError, DexResult};
use dexplugin::grant::{Grant, Grants};
use dexplugin::manifest::{is_plugin_name, printable, PluginManifest};
use dexplugin::order::Order;
use dexplugin::package;
use dexplugin::record::{InstallRecord, InstallRecords};
pub use differences::same_place;
use differences::{differences, other_signer, EDITED};
use files::{installed_files, is_same, Kept, Swap};
use holdings::{hand_over, Holdings};
pub use replace::replace_plugin;
use std::path::{Path, PathBuf};

/// Where the version of `name` that was replaced is kept.
pub(crate) fn previous_folder(data_dir: &Path, name: &str) -> PathBuf {
    data_dir.join("plugin-previous").join(name)
}

/// Another version of an installed plugin, checked and waiting to take its
/// place. Dropping it leaves the plugin as it is.
pub struct PendingUpdate {
    data_dir: PathBuf,
    staging: Staging,
    manifest: PluginManifest,
    /// What is to be recorded of it.
    record: Option<InstallRecord>,
    replaced: String,
    warnings: Vec<String>,
    holdings: Holdings,
}

/// The plugin in `source`, a folder or a `.zip` of one, ready to replace the
/// installed plugin of its name. `None` if that is what is installed.
pub fn prepare_update(data_dir: &Path, source: &Path) -> DexResult<Option<PendingUpdate>> {
    let from = std::path::absolute(source)?.display().to_string();
    prepare_update_from(data_dir, source, &from)
}

/// [`prepare_update`], recording `from` as where the plugin came from.
pub(crate) fn prepare_update_from(
    data_dir: &Path,
    source: &Path,
    from: &str,
) -> DexResult<Option<PendingUpdate>> {
    let (staging, manifest) = stage(data_dir, source)?;
    let name = &manifest.name;
    let target = installed_folder(data_dir, name)?;
    let files = staging.files();
    if is_same(&target, &files)? {
        return Ok(None);
    }
    let installed = PluginManifest::load_from_dir(&target).ok();
    let record = InstallRecords::new(data_dir).load(name)?;
    let mut new = InstallRecord::new(source, &files, &manifest)?;
    new.source = from.to_string();
    let mut warnings = differences(
        &target,
        installed.as_ref(),
        record.as_ref(),
        &manifest,
        from,
    );
    let pinned = record.as_ref().and_then(|record| record.signer.as_deref());
    warnings.extend(other_signer(pinned, new.signer.as_deref()));
    let same = (record.as_ref()).is_some_and(|before| same_plugin(before, &new));
    let holdings = if same {
        Holdings::Kept
    } else {
        Holdings::Unproven
    };
    let replaced = version_of(installed.as_ref(), record.as_ref());
    Ok(Some(PendingUpdate {
        data_dir: data_dir.to_path_buf(),
        staging,
        manifest,
        record: Some(new),
        replaced,
        warnings,
        holdings,
    }))
}

/// The version of `name` that was last replaced, ready to take its place again.
pub fn prepare_rollback(data_dir: &Path, name: &str) -> DexResult<PendingUpdate> {
    let none = || DexError::plugin(format!("No previous version of '{name}' is kept"));
    if !is_plugin_name(name) {
        return Err(none());
    }
    let target = installed_folder(data_dir, name)?;
    let previous = previous_folder(data_dir, name);
    let files = previous.join("files");
    if !files.is_dir() {
        return Err(none());
    }
    // All of it, the user's own files included; only what a plugin is made of
    // is ever run.
    let staging = Staging::new(data_dir)?;
    copy_files(&installed_files(&files)?, &staging.files())?;
    let manifest = read(&staging.files())?;
    if manifest.name != name {
        return Err(none());
    }
    let installed = PluginManifest::load_from_dir(&target).ok();
    let record = InstallRecords::new(data_dir).load(name)?;
    let edited = installed
        .as_ref()
        .zip(record.as_ref())
        .is_some_and(|(installed, record)| record.changed(&target, installed));
    let kept = InstallRecords::new(&previous).load(name)?;
    let mut warnings: Vec<String> = edited.then(|| EDITED.to_string()).into_iter().collect();
    let signer = |record: &Option<InstallRecord>| record.as_ref()?.signer.clone();
    warnings.extend(other_signer(
        signer(&record).as_deref(),
        signer(&kept).as_deref(),
    ));
    // Without a record of the installed version, nothing tells that what it
    // holds is the kept one's.
    let holdings = match record.as_ref().map(|record| &record.set_aside) {
        Some(None) => Holdings::Kept,
        Some(Some(folder)) => Holdings::Returned(folder.clone()),
        None => Holdings::Returned(String::new()),
    };
    Ok(PendingUpdate {
        data_dir: data_dir.to_path_buf(),
        staging,
        manifest,
        record: kept,
        replaced: version_of(installed.as_ref(), record.as_ref()),
        warnings,
        holdings,
    })
}

impl PendingUpdate {
    /// The manifest of the version that waits.
    pub fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    /// The installed version.
    pub fn replaced_version(&self) -> &str {
        &self.replaced
    }

    /// What the user should know before agreeing: that it may not be the same
    /// plugin, or that something of the installed one would go.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Whether nothing shows that this is the installed plugin: applied as it
    /// is, it takes over none of its settings, stored data or grants.
    pub fn may_be_another(&self) -> bool {
        matches!(self.holdings, Holdings::Unproven)
    }

    /// The user's word that a version that [may be another
    /// plugin](Self::may_be_another) is the same one.
    pub fn is_the_same(&mut self) {
        if self.may_be_another() {
            self.holdings = Holdings::Kept;
        }
    }

    /// Whether the waiting version takes over what the installed one holds.
    pub fn keeps_holdings(&self) -> bool {
        matches!(self.holdings, Holdings::Kept)
    }

    /// Put the waiting version in place, keeping the replaced one. `answer` is
    /// what the user has just allowed of it. Without one, a version that takes
    /// over may need no more than was accepted before and keeps no more than it
    /// asks for, and any other is allowed nothing.
    pub fn apply(self, answer: Option<Grant>) -> DexResult<PluginManifest> {
        let keeps = self.keeps_holdings();
        let name = &self.manifest.name;
        let plugins = self.data_dir.join("plugins");
        let target = plugins.join(name);
        let grants = Grants::new(&plugins);
        let held = grants.get(name);
        let grant = match (answer, &held) {
            (Some(answer), _) => Some(answer),
            (None, Some(held)) if keeps && !held.refused => {
                let narrowed = held.narrow(&self.manifest).ok_or_else(|| {
                    DexError::plugin(format!("'{name}' needs more than was accepted of it"))
                })?;
                Some(Grant::of(&narrowed, &[]))
            }
            _ => None,
        };
        let records = InstallRecords::new(&self.data_dir);
        let record = records.load(name)?;
        // Before anything of it moves, so that it is there even if the process
        // ends midway.
        let kept = Kept::keep(
            self.staging.path(),
            previous_folder(&self.data_dir, name),
            &target,
            name,
            record.as_ref(),
        )?;
        let aside = self.staging.path().join("aside");
        let mut swap = Swap::new(target, self.staging.files(), aside);
        let mut moves = Moves::default();
        let mut new = self.record.clone();
        // A version that is not whole is not kept, and what is kept from before
        // it may be another plugin's than the new one: not to take over.
        let stranger = kept.is_none() && !follows_previous(&self.data_dir, name, new.as_ref());
        let current = record.as_ref();
        let handed = hand_over(&self.data_dir, name, &self.holdings, current, &mut moves);
        let moved = handed.and_then(|set_aside| {
            swap.make().map(|()| set_aside).map_err(|e| {
                DexError::plugin(format!(
                    "Cannot move the files of '{name}', is something in its folder open? {e}"
                ))
            })
        });
        let replaced = moved.and_then(|set_aside| {
            if let Some(new) = &mut new {
                new.set_aside = set_aside.or_else(|| stranger.then(String::new));
            }
            save_record(&records, name, new.as_ref())?;
            match grant {
                Some(grant) => grants.set(name, Some(grant)),
                None => Ok(()),
            }
        });
        let Err(e) = replaced else {
            if !keeps {
                if let Err(e) = Order::new(&plugins).forget(name) {
                    tracing::warn!("Failed to forget the place of {name}: {e}");
                }
            }
            return Ok(self.manifest);
        };
        if let Err(failed) = swap.undo() {
            // What is kept stays: it may be the only whole copy.
            return Err(DexError::plugin(format!(
                "{e}; and the installed version could not be put back ({failed}): \
                 `dexcli plugin rollback {name}` brings it back"
            )));
        }
        if let Err(failed) = save_record(&records, name, record.as_ref()) {
            tracing::warn!("Failed to restore the record of {name}: {failed}");
        }
        moves.undo();
        if !keeps {
            if let Err(failed) = grants.set(name, held) {
                tracing::warn!("Failed to restore what was accepted of {name}: {failed}");
            }
        }
        if let Some(kept) = kept {
            kept.undo();
        }
        Err(e)
    }
}

/// Whether `new` may take over from the version of `name` kept as the previous
/// one.
fn follows_previous(data_dir: &Path, name: &str, new: Option<&InstallRecord>) -> bool {
    let previous = InstallRecords::new(&previous_folder(data_dir, name)).load(name);
    let previous = previous.ok().flatten();
    (previous.zip(new)).is_some_and(|(previous, new)| same_plugin(&previous, new))
}

/// The files of the plugin in `source`, copied to where no plugin is loaded
/// from, and the manifest of that copy.
fn stage(data_dir: &Path, source: &Path) -> DexResult<(Staging, PluginManifest)> {
    let staging = Staging::new(data_dir)?;
    let folder = if source.is_file() {
        let unpacked = staging.path().join("unpacked");
        package::unpack(source, &unpacked)?;
        unpacked
    } else {
        source.to_path_buf()
    };
    let manifest = read(&folder)?;
    let files = staging.files();
    copy_files(&package::package_files(&folder, &manifest)?, &files)?;
    // From the copy: the source may have changed since it was first read.
    let manifest = read(&files)?;
    Ok((staging, manifest))
}

/// The folder `name` is installed in, under that very name.
fn installed_folder(data_dir: &Path, name: &str) -> DexResult<PathBuf> {
    let plugins = data_dir.join("plugins");
    let found = std::fs::read_dir(&plugins)
        .into_iter()
        .flatten()
        .flatten()
        .find(|entry| entry.file_name() == name);
    let kind = found.map(|entry| entry.file_type()).transpose()?;
    match kind {
        Some(kind) if kind.is_dir() => Ok(plugins.join(name)),
        // Its files would be moved out of wherever it leads.
        Some(kind) if kind.is_symlink() => Err(DexError::plugin(format!(
            "Plugin '{name}' is a link to another folder: change what is there"
        ))),
        _ => Err(DexError::plugin(format!(
            "Plugin '{name}' is not installed: `dexcli plugin install` adds it"
        ))),
    }
}

fn save_record(
    records: &InstallRecords,
    name: &str,
    record: Option<&InstallRecord>,
) -> DexResult<()> {
    match record {
        Some(record) => records.save(name, record),
        None => records.remove(name),
    }
}

fn version_of(manifest: Option<&PluginManifest>, record: Option<&InstallRecord>) -> String {
    let version = manifest
        .map(|manifest| &manifest.version)
        .or(record.map(|record| &record.version));
    version.map_or_else(|| "?".to_string(), |version| printable(version))
}
