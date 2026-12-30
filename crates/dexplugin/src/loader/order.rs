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
        // One never accepted and never placed gets its place when accepted.
        let placed = self.order.read();
        let rest = (self.in_order().into_iter())
            .map(|manifest| manifest.name)
            .filter(|name| !first.contains(name))
            .filter(|name| placed.contains(name) || self.granted(name).is_some());
        let names: Vec<String> = first.iter().cloned().chain(rest).collect();
        self.order.write(&names)
    }

    /// Give `name`, about to be accepted, the last place, unless it has one.
    pub(super) fn join_order(&self, name: &str) -> DexResult<()> {
        let mut names = self.order.read();
        if names.iter().any(|placed| placed == name) {
            return Ok(());
        }
        // Those accepted before there was an order go by name, ahead of it.
        let mut earlier: Vec<String> = (self.plugins().into_iter())
            .map(|manifest| manifest.name)
            .filter(|other| other != name && !names.contains(other))
            .filter(|other| self.granted(other).is_some())
            .collect();
        earlier.sort();
        names.extend(earlier);
        names.push(name.to_string());
        self.order.write(&names)
    }
}
