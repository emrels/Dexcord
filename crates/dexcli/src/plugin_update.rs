//! Replacing an installed plugin with another version of it, and going back to
//! the one that was replaced. The plugin's folder stays where it is, so what it
//! stored never moves.

mod files;

use crate::consent::{accept_plugin, ask_consent};
use crate::plugin_install::{copy_files, read, Staging};
use dexcore::{DexError, DexResult};
use dexplugin::grant::{Grant, Grants};
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{is_plugin_name, printable, PluginManifest};
use dexplugin::package;
use dexplugin::permission;
use dexplugin::record::{InstallRecord, InstallRecords};
use files::{installed_files, is_same, Kept, Swap};
use semver::Version;
use std::io::{BufRead, Write};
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
    let replaced = version_of(installed.as_ref(), record.as_ref());
    Ok(Some(PendingUpdate {
        data_dir: data_dir.to_path_buf(),
        staging,
        manifest,
        record: Some(new),
        replaced,
        warnings,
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
    Ok(PendingUpdate {
        data_dir: data_dir.to_path_buf(),
        staging,
        manifest,
        record: InstallRecords::new(&previous).load(name)?,
        replaced: version_of(installed.as_ref(), record.as_ref()),
        warnings: edited.then(|| EDITED.to_string()).into_iter().collect(),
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

    /// Put the waiting version in place, keeping the replaced one. `answer` is
    /// what the user has just allowed of it; without one it may need no more
    /// than was accepted before, and keeps no more than it asks for.
    pub fn apply(self, answer: Option<Grant>) -> DexResult<PluginManifest> {
        let name = &self.manifest.name;
        let plugins = self.data_dir.join("plugins");
        let target = plugins.join(name);
        let grants = Grants::new(&plugins);
        let held = grants.get(name);
        let grant = match (answer, &held) {
            (Some(answer), _) => Some(answer),
            (None, Some(held)) if !held.refused => {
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
        let moved = swap.make().map_err(|e| {
            DexError::plugin(format!(
                "Cannot move the files of '{name}', is something in its folder open? {e}"
            ))
        });
        let replaced = moved.and_then(|()| {
            save_record(&records, name, self.record.as_ref())?;
            match grant {
                Some(grant) => grants.set(name, Some(grant)),
                None => Ok(()),
            }
        });
        let Err(e) = replaced else {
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
        if let Some(kept) = kept {
            kept.undo();
        }
        Err(e)
    }
}

/// Put the version that waits in place of the installed one, after asking what
/// needs asking on `out`: first about anything that is warned of. A no leaves
/// the installed version.
pub fn replace_plugin(
    loader: &PluginLoader,
    update: PendingUpdate,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> DexResult<()> {
    let manifest = update.manifest().clone();
    let name = &manifest.name;
    let version = printable(&manifest.version);
    writeln!(out, "'{name}' {} -> {version}", update.replaced_version())?;
    for warning in update.warnings() {
        writeln!(out, "  {warning}")?;
    }
    if !update.warnings().is_empty() && !agreed("Replace it?", answers, out)? {
        writeln!(out, "Nothing changed")?;
        return Ok(());
    }
    let held = loader.granted(name);
    let needs_more = |held: &&Grant| held.narrow(&manifest).is_none();
    let answer = match held.as_ref().filter(needs_more) {
        // Asked before anything changes.
        Some(held) => match ask_consent(&manifest, Some(held), answers, out)? {
            Some(refused) => Some(Grant::of(&manifest, &refused)),
            None => {
                writeln!(out, "Nothing changed: the installed version stays")?;
                return Ok(());
            }
        },
        None => None,
    };
    let asked = answer.is_some();
    update.apply(answer)?;
    writeln!(out, "Plugin '{name}' is now v{version}")?;
    match held {
        None => accept_plugin(loader, &manifest, answers, out)?,
        Some(held) if !asked => {
            let off: Vec<&str> = (manifest.optional_permissions.iter())
                .filter(|optional| !permission::allows(&held.permissions, **optional))
                .map(|optional| optional.name())
                .collect();
            if !off.is_empty() {
                writeln!(
                    out,
                    "Off until you allow them: {} (dexcli plugin accept {name})",
                    off.join(", ")
                )?;
            }
        }
        Some(_) => {}
    }
    Ok(())
}

fn agreed(question: &str, answers: &mut impl BufRead, out: &mut impl Write) -> DexResult<bool> {
    write!(out, "{question} [y/N] ")?;
    out.flush()?;
    let mut answer = String::new();
    answers.read_line(&mut answer)?;
    let answer = answer.trim().to_ascii_lowercase();
    Ok(answer == "y" || answer == "yes")
}

const EDITED: &str = "Its installed files were edited; they are kept as the previous version";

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

/// Everyone a manifest says wrote the plugin.
fn authors(manifest: &PluginManifest) -> String {
    let others = manifest.about.authors.iter().map(|author| &author.name);
    let names: Vec<String> = manifest
        .author
        .iter()
        .chain(others)
        .map(|name| printable(name))
        .collect();
    if names.is_empty() {
        "not named".to_string()
    } else {
        names.join(", ")
    }
}

/// Whether what was installed from `before` may be followed by what comes from
/// `now` without a word: the same path or address, or another release of the
/// same GitHub repository.
pub fn same_place(before: &str, now: &str) -> bool {
    fn place(source: &str) -> &str {
        source
            .strip_prefix("https://github.com/")
            .and_then(|path| path.split_once("/releases/download/"))
            .map_or(source, |(repository, _)| repository)
    }
    place(before) == place(now)
}

/// What to say where the installed version was signed with `before` and the
/// new one is not.
fn other_signer(before: Option<&str>, now: Option<&str>) -> Option<String> {
    let before = before?;
    let was = package::fingerprint(before);
    match now {
        Some(now) if now == before => None,
        Some(now) => Some(format!(
            "It was signed with the key {was}, and this version with {}",
            package::fingerprint(now)
        )),
        None => Some(format!(
            "It was signed with the key {was}, and this version is not signed"
        )),
    }
}

/// What tells that `new` may not be the plugin that is installed in `target`,
/// or that replacing it loses something.
fn differences(
    target: &Path,
    installed: Option<&PluginManifest>,
    record: Option<&InstallRecord>,
    new: &PluginManifest,
    source: &str,
) -> Vec<String> {
    let mut found = Vec::new();
    match record {
        None => found.push("It was not installed by Dexcord".to_string()),
        Some(record) if !same_place(&record.source, source) => found.push(format!(
            "It was installed from {}",
            printable(&record.source)
        )),
        Some(_) => {}
    }
    let Some(installed) = installed else {
        found.push("The installed manifest cannot be read".to_string());
        return found;
    };
    if record.is_some_and(|record| record.changed(target, installed)) {
        found.push(EDITED.to_string());
    }
    let (before, now) = (authors(installed), authors(new));
    if before != now {
        found.push(format!("Its author was {before}, and is now {now}"));
    }
    if installed.repository != new.repository {
        let named = |repository: &Option<String>| {
            repository
                .as_deref()
                .map_or_else(|| "not named".to_string(), printable)
        };
        found.push(format!(
            "Its repository was {}, and is now {}",
            named(&installed.repository),
            named(&new.repository)
        ));
    }
    if let (Ok(installed), Ok(new)) = (
        Version::parse(&installed.version),
        Version::parse(&new.version),
    ) {
        if new < installed {
            found.push("This version is older than the installed one".to_string());
        }
    }
    found
}
