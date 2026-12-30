//! Which plugin goes before which.

use super::PluginLoader;
use crate::manifest::PluginManifest;
use dexcore::{DexError, DexResult};

impl PluginLoader {
    /// The installed plugins, first to last.
    pub fn in_order(&self) -> Vec<PluginManifest> {
        let mut manifests = self.plugins();
        self.order
            .sort(&mut manifests, |manifest| manifest.name.as_str());
        manifests
    }

    /// Put `first` ahead of all others, in the order given; those keep theirs.
    /// Nothing changes if one of them is not installed or is named twice.
    pub fn put_first(&self, first: &[String]) -> DexResult<()> {
        for (at, name) in first.iter().enumerate() {
            if self.get(name).is_none() {
                return Err(DexError::PluginNotFound { name: name.clone() });
            }
            if first[..at].contains(name) {
                return Err(DexError::plugin(format!("'{name}' is named twice")));
            }
        }
        // What has a place keeps it, also while it cannot be loaded; one never
        // accepted and never placed gets its place when accepted.
        let names = self.order.read();
        let rest = (self.with_the_accepted(names).into_iter()).filter(|name| !first.contains(name));
        let names: Vec<String> = first.iter().cloned().chain(rest).collect();
        self.order.write(&names)
    }

    /// Give `name`, which is accepted or about to be, a place if it has none:
    /// the last, or its own among those accepted before there was an order.
    pub(super) fn join_order(&self, name: &str) -> DexResult<()> {
        let placed = self.order.read();
        let had = placed.len();
        let mut names = self.with_the_accepted(placed);
        if !names.iter().any(|placed| placed == name) {
            names.push(name.to_string());
        }
        match names.len() == had {
            true => Ok(()),
            false => self.order.write(&names),
        }
    }

    /// `names`, followed by what is accepted and has no place in them, by name:
    /// the places those have as long as nobody gave them others.
    fn with_the_accepted(&self, mut names: Vec<String>) -> Vec<String> {
        let mut unplaced = self.grants.accepted();
        unplaced.retain(|name| !names.contains(name));
        names.extend(unplaced);
        names
    }
}
