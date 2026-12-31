//! Moving the files of an installed plugin about. What it stored stays where it
//! is, and whatever is moved can be moved back.

use crate::plugin_install::{copy_files, read, remove_folder};
use dexcore::DexResult;
use dexplugin::manifest::{resolve_code_path, PluginManifest};
use dexplugin::package;
use dexplugin::record::{InstallRecord, InstallRecords};
use dexplugin::storage::is_storage_file;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The files of an installed plugin's folder, by their path in it: all but what
/// it stored. A link is neither followed nor listed.
pub(super) fn installed_files(folder: &Path) -> DexResult<Vec<(String, PathBuf)>> {
    let mut files = Vec::new();
    let mut folders = vec![(String::new(), folder.to_path_buf())];
    while let Some((prefix, folder)) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name();
            let kind = entry.file_type()?;
            if prefix.is_empty() && !kind.is_dir() && is_storage_file(&name) {
                continue;
            }
            let name = format!("{prefix}{}", name.to_string_lossy());
            if kind.is_dir() {
                folders.push((format!("{name}/"), entry.path()));
            } else if kind.is_file() {
                files.push((name, entry.path()));
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Whether the plugin in `installed` is made of just the files of `staged`.
/// What else the user keeps in its folder does not count.
pub(super) fn is_same(installed: &Path, staged: &Path) -> DexResult<bool> {
    let Ok(manifest) = PluginManifest::load_from_dir(installed) else {
        return Ok(false);
    };
    let Ok(mut one) = package::package_files(installed, &manifest) else {
        return Ok(false);
    };
    let mut other = package::package_files(staged, &read(staged)?)?;
    if one.len() != other.len() {
        return Ok(false);
    }
    one.sort();
    other.sort();
    for ((name, path), (other_name, other_path)) in one.iter().zip(&other) {
        if name != other_name || std::fs::read(path)? != std::fs::read(other_path)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The installed version, put where the previous one is kept. The one that was
/// there waits until it is known to be needed no longer.
pub(super) struct Kept {
    previous: PathBuf,
    older: Option<PathBuf>,
}

impl Kept {
    /// Keep what is in `target` with its `record` in `previous`, by way of
    /// `staging`. `None`, and nothing done, if what is there is not a whole
    /// plugin: a copy of it would replace one that may be.
    pub(super) fn keep(
        staging: &Path,
        previous: PathBuf,
        target: &Path,
        name: &str,
        record: Option<&InstallRecord>,
    ) -> DexResult<Option<Self>> {
        let whole = PluginManifest::load_from_dir(target)
            .is_ok_and(|manifest| resolve_code_path(target, &manifest).is_some());
        if !whole {
            return Ok(None);
        }
        let copy = staging.join("replaced");
        copy_files(&installed_files(target)?, &copy.join("files"))?;
        if let Some(record) = record {
            InstallRecords::new(&copy).save(name, record)?;
        }
        if let Some(parent) = previous.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let older = previous.exists().then(|| staging.join("older"));
        if let Some(older) = &older {
            std::fs::rename(&previous, older)?;
        }
        let kept = Self { previous, older };
        if let Err(e) = std::fs::rename(copy, &kept.previous) {
            kept.undo();
            return Err(e.into());
        }
        Ok(Some(kept))
    }

    /// Keep again what was kept before.
    pub(super) fn undo(self) {
        let restored = remove_folder(&self.previous).and_then(|()| match &self.older {
            Some(older) => Ok(std::fs::rename(older, &self.previous)?),
            None => Ok(()),
        });
        if let Err(e) = restored {
            tracing::warn!("Failed to restore {}: {e}", self.previous.display());
        }
    }
}

/// The files of one folder put in place of another's, until undone. They are
/// moved, not copied or deleted, so a failure midway can be taken back.
pub(super) struct Swap {
    folder: PathBuf,
    from: PathBuf,
    /// Where what was in `folder` goes.
    aside: PathBuf,
    moved_out: Vec<OsString>,
    moved_in: Vec<OsString>,
}

impl Swap {
    /// Nothing is moved until [`Swap::make`].
    pub(super) fn new(folder: PathBuf, from: PathBuf, aside: PathBuf) -> Self {
        Self {
            folder,
            from,
            aside,
            moved_out: Vec::new(),
            moved_in: Vec::new(),
        }
    }

    /// Put the files of `from` in `folder` in place of all it holds but what the
    /// plugin stored. After an error [`Swap::undo`] takes back what was moved.
    pub(super) fn make(&mut self) -> DexResult<()> {
        std::fs::create_dir_all(&self.aside)?;
        for name in entries(&self.folder)? {
            std::fs::rename(self.folder.join(&name), self.aside.join(&name))?;
            self.moved_out.push(name);
        }
        for name in entries(&self.from)? {
            std::fs::rename(self.from.join(&name), self.folder.join(&name))?;
            self.moved_in.push(name);
        }
        Ok(())
    }

    /// Everything back where it was. All of it is tried; the first failure is
    /// returned.
    pub(super) fn undo(&self) -> DexResult<()> {
        let back =
            (self.moved_in.iter()).map(|name| (self.folder.join(name), self.from.join(name)));
        let out =
            (self.moved_out.iter()).map(|name| (self.aside.join(name), self.folder.join(name)));
        let mut failed = None;
        // Every one is moved, whether or not one before it failed.
        for (from, to) in back.chain(out) {
            if let Err(e) = std::fs::rename(from, to) {
                failed.get_or_insert(e);
            }
        }
        failed.map_or(Ok(()), |e| Err(e.into()))
    }
}

/// What `folder` holds, but for the files a plugin stored.
fn entries(folder: &Path) -> DexResult<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        if entry.file_type()?.is_dir() || !is_storage_file(&name) {
            names.push(name);
        }
    }
    Ok(names)
}
