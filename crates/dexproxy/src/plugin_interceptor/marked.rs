//! Which messages the client may hold as changed. It keeps messages on disk,
//! so they outlive what is remembered of them here, and one it shows from
//! there must not be saved as it stands. Their numbers alone are written down.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use tracing::warn;

/// Most messages noted; past it the oldest are forgotten, a fifth at a time.
const MAX_MARKED: usize = 50_000;

#[derive(Default)]
pub(super) struct Marked {
    ids: BTreeSet<u64>,
    /// Where they are kept; in memory only without one.
    file: Option<PathBuf>,
    /// Whether the file names some that are no longer among them.
    stale: bool,
}

impl Marked {
    pub(super) fn kept_in(file: PathBuf) -> Self {
        let ids = match fs::read_to_string(&file) {
            Ok(text) => text.lines().filter_map(|line| line.parse().ok()).collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeSet::new(),
            Err(e) => {
                warn!("Cannot read which messages plugins changed: {e}");
                BTreeSet::new()
            }
        };
        Self {
            ids,
            file: Some(file),
            stale: false,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        id.parse().is_ok_and(|id| self.ids.contains(&id))
    }

    /// Note `id`, before the client is given it changed. False where that
    /// cannot be written down.
    pub(super) fn add(&mut self, id: &str) -> bool {
        let Ok(id) = id.parse::<u64>() else {
            return true;
        };
        if self.ids.contains(&id) {
            return true;
        }
        if let Some(file) = &self.file {
            let written = file
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| OpenOptions::new().create(true).append(true).open(file))
                .and_then(|mut file| writeln!(file, "{id}"));
            if let Err(e) = written {
                warn!("Cannot note that a plugin changed a message: {e}");
                return false;
            }
        }
        self.ids.insert(id);
        if self.ids.len() > MAX_MARKED + MAX_MARKED / 5 {
            while self.ids.len() > MAX_MARKED {
                self.ids.pop_first();
            }
            self.stale = true;
        }
        true
    }

    /// The client has been given `id` as it is.
    pub(super) fn remove(&mut self, id: &str) {
        if id.parse().is_ok_and(|id: u64| self.ids.remove(&id)) {
            self.stale = true;
        }
    }

    /// Write the file anew, if it names more than are noted.
    pub(super) fn save(&mut self) {
        let Some(file) = self.file.as_ref().filter(|_| self.stale) else {
            return;
        };
        let text: String = self.ids.iter().map(|id| format!("{id}\n")).collect();
        let new = file.with_extension("new");
        match fs::write(&new, text).and_then(|()| fs::rename(&new, file)) {
            Ok(()) => self.stale = false,
            Err(e) => warn!("Cannot write which messages plugins changed: {e}"),
        }
    }
}
