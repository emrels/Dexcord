//! What a script keeps Discord from sending.

use serde::Deserialize;
use std::collections::BTreeMap;

/// Most blocks one plugin may have at once.
const MOST: usize = 16;

/// Something Discord sends on its own that a plugin may stop, as `dx.block`
/// names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blockable {
    /// That the user is typing.
    Typing,
    /// What the user does in Discord, for its statistics.
    Analytics,
}

/// One plugin's blocks, by the number the engine gave each.
#[derive(Debug, Clone, Default)]
pub(crate) struct Blocks(BTreeMap<u64, Blockable>);

impl Blocks {
    pub(crate) fn add(&mut self, id: u64, what: Blockable) -> Result<(), String> {
        if !self.0.contains_key(&id) && self.0.len() >= MOST {
            return Err(format!("a plugin has at most {MOST} blocks at once"));
        }
        self.0.insert(id, what);
        Ok(())
    }

    pub(crate) fn remove(&mut self, id: u64) {
        self.0.remove(&id);
    }

    pub(crate) fn hold(&self, what: Blockable) -> bool {
        self.0.values().any(|blocked| *blocked == what)
    }
}
