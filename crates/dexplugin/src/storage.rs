//! What a script plugin keeps between runs: JSON values by name, in one file in
//! the plugin's own folder, so that removing the plugin removes them.

use crate::settings::replace_file;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use tracing::warn;
use uuid::Uuid;

const FILE: &str = "storage.json";
/// Marks whose the storage in a folder is: changed whenever it passes to another
/// plugin, so that an instance still running of the one before does not reach
/// it.
const HOLDER: &str = "storage.holder";
/// Longest name of a stored value, in bytes.
const MAX_KEY: usize = 128;
/// Most one plugin may keep, as the size of its file.
const MAX_BYTES: usize = 256 * 1024;

/// Whether a file of this name in a plugin's folder holds what it stored. Such
/// a file changes as the plugin runs and is no reason to load the plugin again.
pub fn is_storage_file(name: &OsStr) -> bool {
    // Then a damaged file set aside, a write under way and the holder's mark.
    // In any case of letters: to Windows it is the same file.
    [FILE, "storage.json.bak", "storage.tmp", HOLDER]
        .iter()
        .any(|file| name.eq_ignore_ascii_case(file))
}

/// Mark the storage in `folder` as passing to another plugin. Returns the mark
/// it had, for [`restore_holder`].
pub fn change_holder(folder: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let before = holder_of(folder);
    std::fs::write(folder.join(HOLDER), Uuid::new_v4().to_string())?;
    Ok(before)
}

/// Take back a [`change_holder`], where the storage did not pass on after all.
pub fn restore_holder(folder: &Path, before: Option<&[u8]>) -> std::io::Result<()> {
    match before {
        Some(mark) => std::fs::write(folder.join(HOLDER), mark),
        None => std::fs::remove_file(folder.join(HOLDER)),
    }
}

fn holder_of(folder: &Path) -> Option<Vec<u8>> {
    std::fs::read(folder.join(HOLDER)).ok()
}

#[derive(Debug, Default)]
struct Kept {
    plugin: String,
    values: BTreeMap<String, Value>,
    bytes: usize,
    /// `None` keeps it in memory only.
    file: Option<PathBuf>,
    /// The file was there when last read or written.
    on_disk: bool,
    changed: bool,
    /// The folder's mark when this was read.
    holder: Option<Vec<u8>>,
    /// The folder's storage is another plugin's now.
    away: bool,
}

/// One plugin's storage. Clones are the same storage.
#[derive(Debug, Clone, Default)]
pub(crate) struct Storage(Arc<Mutex<Kept>>);

/// The storage of every plugin. Instances of one plugin share theirs, so that
/// one that replaces another does not work from an old copy of the file.
#[derive(Debug, Clone, Default)]
pub struct PluginStorages {
    to_disk: bool,
    /// By the plugin's folder.
    open: Arc<Mutex<HashMap<PathBuf, Weak<Mutex<Kept>>>>>,
}

impl PluginStorages {
    /// Keep each plugin's values in `storage.json` in its folder. The default
    /// keeps them in memory only.
    pub fn on_disk() -> Self {
        Self {
            to_disk: true,
            ..Self::default()
        }
    }

    pub(crate) fn open(&self, plugin: &str, folder: &Path) -> Storage {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(kept) = open.get(folder).and_then(Weak::upgrade) {
            let mark = kept
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .holder
                .clone();
            if !self.to_disk || mark == holder_of(folder) {
                return Storage(kept);
            }
        }
        let kept = if self.to_disk {
            Kept::read(plugin, folder.join(FILE))
        } else {
            Kept::default()
        };
        let kept = Arc::new(Mutex::new(kept));
        open.insert(folder.to_path_buf(), Arc::downgrade(&kept));
        Storage(kept)
    }
}

impl Kept {
    fn read(plugin: &str, file: PathBuf) -> Self {
        let plugin = plugin.to_string();
        let holder = file.parent().and_then(holder_of);
        let text = match std::fs::read(&file) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            // Writing would replace what could not be read.
            Err(e) => {
                warn!(%plugin, "Storage is not kept this run, its file cannot be read: {e}");
                return Self::default();
            }
        };
        let mut values: BTreeMap<String, Value> = BTreeMap::new();
        let mut on_disk = false;
        if let Some(text) = text {
            match serde_json::from_slice(&text) {
                Ok(read) => {
                    values = read;
                    on_disk = true;
                }
                Err(_) => {
                    warn!(%plugin, "The storage file is damaged and was set aside");
                    if let Err(e) = std::fs::rename(&file, file.with_extension("json.bak")) {
                        warn!(%plugin, "Storage is not kept this run: {e}");
                        return Self::default();
                    }
                }
            }
        }
        Self {
            plugin,
            bytes: values.iter().map(|(key, value)| size(key, value)).sum(),
            values,
            file: Some(file),
            on_disk,
            changed: false,
            holder,
            away: false,
        }
    }

    /// Forget what is held while the folder's storage is another plugin's, and
    /// read it again should it come back.
    fn follow_holder(&mut self) {
        let Some(file) = &self.file else {
            return;
        };
        let away = file.parent().and_then(holder_of) != self.holder;
        if away == self.away {
            return;
        }
        if away {
            self.forget();
            self.away = true;
        } else {
            *self = Self::read(&self.plugin, file.clone());
        }
    }

    fn forget(&mut self) {
        self.values.clear();
        self.bytes = 0;
        self.on_disk = false;
        self.changed = false;
    }

    /// Forget what was stored once its file is removed from outside, as when
    /// the plugin is uninstalled while it still runs.
    fn forget_if_removed(&mut self) {
        let removed = self.on_disk
            && self
                .file
                .as_ref()
                .is_some_and(|file| matches!(file.try_exists(), Ok(false)));
        if removed {
            self.forget();
        }
    }
}

/// What a value takes of the file: its name, itself and the punctuation.
fn size(key: &str, value: &Value) -> usize {
    Value::from(key).to_string().len() + value.to_string().len() + 2
}

impl Storage {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        kept.follow_holder();
        kept.forget_if_removed();
        kept
    }

    pub(crate) fn get(&self, key: &str) -> Option<Value> {
        self.kept().values.get(key).cloned()
    }

    pub(crate) fn set(&self, key: String, value: Value) -> Result<(), String> {
        if key.len() > MAX_KEY {
            return Err("a storage name is longer than 128 bytes".to_string());
        }
        let mut kept = self.kept();
        let old = kept.values.get(&key);
        if old == Some(&value) {
            return Ok(());
        }
        let bytes = kept.bytes - old.map_or(0, |old| size(&key, old)) + size(&key, &value);
        // What is already too much may still shrink.
        if bytes > MAX_BYTES && bytes > kept.bytes {
            return Err("storage is full: a plugin keeps at most 256 KiB".to_string());
        }
        kept.bytes = bytes;
        kept.values.insert(key, value);
        kept.changed = true;
        Ok(())
    }

    pub(crate) fn delete(&self, key: &str) {
        let mut kept = self.kept();
        if let Some(old) = kept.values.remove(key) {
            kept.bytes -= size(key, &old);
            kept.changed = true;
        }
    }

    /// Write what changed since the last time.
    pub(crate) fn save(&self) {
        // Held while writing, so that two writers do not mix their files.
        let mut kept = self.kept();
        if !kept.changed || kept.away {
            return;
        }
        let Some(file) = &kept.file else {
            return;
        };
        // The folder is not created: without it the plugin is uninstalled.
        let written = serde_json::to_string(&kept.values)
            .map_err(std::io::Error::from)
            .and_then(|text| replace_file(file, &text));
        match written {
            Ok(()) => {
                kept.changed = false;
                kept.on_disk = true;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => kept.forget(),
            Err(e) => warn!(plugin = %kept.plugin, "Could not save storage: {e}"),
        }
    }
}
