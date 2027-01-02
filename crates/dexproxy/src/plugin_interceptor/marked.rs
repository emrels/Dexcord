//! Which messages the client may hold as changed. It keeps messages on disk,
//! so they outlive what is remembered of them here, and one it shows from
//! there must not be saved as it stands. Their numbers alone are written down.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use tracing::warn;

/// Most messages noted; past it those noted longest ago are forgotten, a
/// fifth at a time.
const MAX_MARKED: usize = 50_000;

#[derive(Default)]
pub(super) struct Marked {
    /// Each noted message, with when it was last noted.
    ids: HashMap<u64, u64>,
    /// The same, oldest first.
    order: BTreeMap<u64, u64>,
    next: u64,
    /// Those of an earlier run that the client has not been given since.
    unseen: HashSet<u64>,
    /// Where they are kept; in memory only without one.
    file: Option<PathBuf>,
    /// Whether the file is to be written anew.
    stale: bool,
}

impl Marked {
    pub(super) fn kept_in(file: PathBuf) -> Self {
        let text = fs::read_to_string(&file).unwrap_or_else(|e| {
            if e.kind() != ErrorKind::NotFound {
                warn!("Cannot read which messages plugins changed: {e}");
            }
            String::new()
        });
        let mut marked = Self::default();
        for id in text.lines().filter_map(|line| line.parse().ok()) {
            marked.note(id);
        }
        marked.unseen = marked.ids.keys().copied().collect();
        marked.file = Some(file);
        // A line cut short would run into the next one written.
        marked.stale = !text.is_empty() && !text.ends_with('\n');
        marked.save();
        marked
    }

    pub(super) fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Whether the client may still show `id` as an earlier run changed it.
    pub(super) fn unseen(&self, id: &str) -> bool {
        id.parse().is_ok_and(|id| self.unseen.contains(&id))
    }

    /// The client is being given `id` itself, not a quote of it.
    pub(super) fn seen(&mut self, id: &str) {
        if let Ok(id) = id.parse() {
            self.unseen.remove(&id);
        }
    }

    /// Note `id`, before the client is given it changed. False where that
    /// cannot be written down.
    pub(super) fn add(&mut self, id: &str) -> bool {
        let Ok(id) = id.parse::<u64>() else {
            return true;
        };
        if !self.ids.contains_key(&id) {
            if let Some(file) = &self.file {
                if let Err(e) = append(file, id) {
                    warn!("Cannot note that a plugin changed a message: {e}");
                    return false;
                }
            }
        }
        self.note(id);
        if self.ids.len() > MAX_MARKED + MAX_MARKED / 5 {
            while self.ids.len() > MAX_MARKED {
                let Some((_, oldest)) = self.order.pop_first() else {
                    break;
                };
                self.ids.remove(&oldest);
                self.unseen.remove(&oldest);
            }
            self.stale = true;
        }
        true
    }

    /// The client holds `id` as it is.
    pub(super) fn remove(&mut self, id: &str) {
        let Ok(id) = id.parse::<u64>() else {
            return;
        };
        if let Some(at) = self.ids.remove(&id) {
            self.order.remove(&at);
            self.unseen.remove(&id);
            self.stale = true;
        }
    }

    /// Write the file anew, if it is to be.
    pub(super) fn save(&mut self) {
        let Some(file) = self.file.as_ref().filter(|_| self.stale) else {
            return;
        };
        let text: String = self.order.values().map(|id| format!("{id}\n")).collect();
        match replace(file, &text) {
            Ok(()) => self.stale = false,
            Err(e) => warn!("Cannot write which messages plugins changed: {e}"),
        }
    }

    /// Have `id` be the one noted last.
    fn note(&mut self, id: u64) {
        if let Some(at) = self.ids.insert(id, self.next) {
            self.order.remove(&at);
        }
        self.order.insert(self.next, id);
        self.next += 1;
    }
}

fn append(file: &Path, id: u64) -> std::io::Result<()> {
    file.parent().map_or(Ok(()), fs::create_dir_all)?;
    let mut file = OpenOptions::new().create(true).append(true).open(file)?;
    // In one write, so that a line is not left without its end.
    file.write_all(format!("{id}\n").as_bytes())
}

/// Put `text` in the place of `file`, all of it or none.
fn replace(file: &Path, text: &str) -> std::io::Result<()> {
    let new = file.with_extension("new");
    let mut out = File::create(&new)?;
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    drop(out);
    fs::rename(&new, file)
}
