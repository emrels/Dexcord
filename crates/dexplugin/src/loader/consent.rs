//! What the user accepted decides what of a loaded plugin may run.

use super::{load_states, save_states, PluginLoader};
use crate::grant::Grant;
use crate::manifest::{LoadedPlugin, PluginManifest};
use crate::permission::Permission;
use dexcore::DexResult;

impl PluginLoader {
    /// Accept what `manifest`, as the user was shown it, asks for, but for the
    /// optional permissions `refused`; and switch the plugin on.
    pub fn accept(&self, manifest: &PluginManifest, refused: &[Permission]) -> DexResult<()> {
        self.give(&manifest.name, Grant::of(manifest, refused))
    }

    /// Keep `grant`, what the user was shown and allowed, and switch `name` on.
    pub fn give(&self, name: &str, grant: Grant) -> DexResult<()> {
        self.join_order(name)?;
        self.grants.set(name, Some(grant))?;
        if let Some(plugin) = self.plugins.write().get_mut(name) {
            plugin.enabled = true;
        }
        self.store_state(name, true)
    }

    /// Keep what the user allowed when asked. A plugin allowed for the first
    /// time is switched on; one allowed before keeps its switch.
    pub fn allow(&self, name: &str, grant: Grant) -> DexResult<()> {
        match self.granted(name) {
            Some(_) => self.change(name, grant),
            None => self.give(name, grant),
        }
    }

    /// Change what an allowed plugin holds, leaving its switch as it is.
    pub fn change(&self, name: &str, grant: Grant) -> DexResult<()> {
        self.grants.set(name, Some(grant))
    }

    /// Persist one switch. The file is read again first: another program may
    /// have changed it since, as the menu does while a question waits.
    pub(super) fn store_state(&self, name: &str, enabled: bool) -> DexResult<()> {
        let mut states = self.states.write();
        *states = load_states(&self.state_path)?;
        states.insert(name.to_string(), enabled);
        save_states(&self.state_path, &states)
    }

    /// Take back what was accepted of `name`, or refuse it: it does not run
    /// until accepted. Returns whether anything had been accepted.
    pub fn revoke(&self, name: &str) -> DexResult<bool> {
        let had = self.grants.get(name).is_some_and(|grant| !grant.refused);
        if had {
            // So that accepting it again finds it where it was.
            self.join_order(name)?;
        }
        self.grants.set(name, Some(Grant::no()))?;
        Ok(had)
    }

    /// Whether the user has yet to say: `name` is new, or has come to need
    /// more than was accepted.
    pub fn awaits_answer(&self, name: &str) -> bool {
        match (self.get(name), self.grants.get(name)) {
            (Some(_), None) => true,
            (Some(manifest), Some(grant)) => !grant.refused && grant.narrow(&manifest).is_none(),
            (None, _) => false,
        }
    }

    /// What was accepted of `name`, if anything.
    pub fn granted(&self, name: &str) -> Option<Grant> {
        self.grants.get(name).filter(|grant| !grant.refused)
    }

    /// The manifest `name` runs with, if what it needs has been accepted.
    pub fn accepted(&self, name: &str) -> Option<PluginManifest> {
        let manifest = self.get(name)?;
        self.grants.get(name)?.narrow(&manifest)
    }

    /// The plugin as it is to run: switched on, accepted, and holding no more
    /// than was accepted.
    pub fn runnable(&self, name: &str) -> Option<LoadedPlugin> {
        let manifest = self.accepted(name)?;
        let plugin = self.get_loaded(name).filter(|plugin| plugin.enabled)?;
        Some(LoadedPlugin { manifest, ..plugin })
    }
}
