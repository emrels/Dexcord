//! Whose the settings, stored data and grants under a plugin's name are. A name
//! is not enough to tell: whoever writes a plugin chooses it.

use crate::plugin_update::same_place;
use dexcore::DexResult;
use dexplugin::record::{InstallRecord, InstallRecords};
use dexplugin::storage::{change_holder, restore_holder};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// A plugin's settings, the copy kept of them and a write under way.
const SETTINGS: [&str; 3] = ["json", "json.bak", "tmp"];
/// What a plugin stored, likewise.
const STORAGE: [&str; 3] = ["storage.json", "storage.json.bak", "storage.tmp"];

/// Whether what `now` records is the plugin `before` recorded: signed with the
/// same key or, where that one was not signed, from the same place.
pub(crate) fn same_plugin(before: &InstallRecord, now: &InstallRecord) -> bool {
    match &before.signer {
        Some(key) => now.signer.as_ref() == Some(key),
        None => same_place(&before.source, &now.source),
    }
}

/// Where what is set aside under `name` is kept.
pub(crate) fn set_aside_root(data_dir: &Path, name: &str) -> PathBuf {
    data_dir.join("plugin-set-aside").join(name)
}

/// Where the installed `name` had what it did not take over set aside, if there
/// was anything.
pub fn set_aside_folder(data_dir: &Path, name: &str) -> Option<PathBuf> {
    let record = InstallRecords::new(data_dir).load(name).ok()??;
    let folder = record.set_aside.filter(|folder| !folder.is_empty())?;
    Some(set_aside_root(data_dir, name).join(folder))
}

/// A plugin's folder, and what marked whose its storage was.
type Holder = (PathBuf, Option<Vec<u8>>);

/// Files that were moved, until undone.
#[derive(Default)]
pub(crate) struct Moves {
    files: Vec<(PathBuf, PathBuf)>,
    holder: Option<Holder>,
}

impl Moves {
    /// Move `from`, if it is there.
    fn file(&mut self, from: PathBuf, to: PathBuf) -> DexResult<()> {
        if !from.try_exists()? {
            return Ok(());
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(&from, &to)?;
        self.files.push((from, to));
        Ok(())
    }

    /// Everything back where it was, the last moved first.
    pub(crate) fn undo(&self) {
        for (from, to) in self.files.iter().rev() {
            if let Err(e) = std::fs::rename(to, from) {
                tracing::warn!("Failed to move {} back: {e}", to.display());
            }
        }
        if let Some((folder, before)) = &self.holder {
            if let Err(e) = restore_holder(folder, before.as_deref()) {
                tracing::warn!("Failed to mark {} as it was: {e}", folder.display());
            }
        }
    }
}

/// Each file a plugin's settings and storage may be in, beside where it goes in
/// `aside`.
fn held_files(data_dir: &Path, name: &str, aside: &Path) -> Vec<(PathBuf, PathBuf)> {
    let settings = SETTINGS.map(|extension| {
        let file = format!("{name}.{extension}");
        let kept = aside.join("settings").join(&file);
        (data_dir.join("plugin-settings").join(file), kept)
    });
    let storage = STORAGE.map(|file| {
        let folder = data_dir.join("plugins").join(name);
        (folder.join(file), aside.join("storage").join(file))
    });
    settings.into_iter().chain(storage).collect()
}

/// Move the settings and stored data under `name` to a folder of their own.
/// Returns its name, or `None` if there was nothing to move.
pub(crate) fn set_aside(
    data_dir: &Path,
    name: &str,
    moves: &mut Moves,
) -> DexResult<Option<String>> {
    let root = set_aside_root(data_dir, name);
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut folder = seconds.to_string();
    let mut next = 1;
    while root.join(&folder).try_exists()? {
        folder = format!("{seconds}-{next}");
        next += 1;
    }
    // First, so that a running instance of the plugin that held them reaches
    // neither what is moved nor what comes in its place.
    let plugin = data_dir.join("plugins").join(name);
    let marked = change_holder(&plugin)?;
    moves.holder = Some((plugin, marked));
    let before = moves.files.len();
    for (held, kept) in held_files(data_dir, name, &root.join(&folder)) {
        moves.file(held, kept)?;
    }
    Ok((moves.files.len() > before).then_some(folder))
}

/// Move back what [`set_aside`] put in `folder`.
pub(crate) fn bring_back(
    data_dir: &Path,
    name: &str,
    folder: &str,
    moves: &mut Moves,
) -> DexResult<()> {
    // A name, as `set_aside` gave it, and nothing that leads elsewhere.
    let Some(folder) = Path::new(folder).file_name() else {
        return Ok(());
    };
    let aside = set_aside_root(data_dir, name).join(folder);
    for (held, kept) in held_files(data_dir, name, &aside) {
        moves.file(kept, held)?;
    }
    Ok(())
}
