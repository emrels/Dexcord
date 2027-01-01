//! What becomes of the settings, stored data and grants of an installed plugin
//! when another version takes its place.

use crate::plugin_identity::{bring_back, set_aside, Moves};
use dexcore::DexResult;
use dexplugin::grant::Grants;
use dexplugin::record::{InstallRecord, InstallRecords};
use std::path::Path;

pub(super) enum Holdings {
    /// The one that waits takes them over.
    Kept,
    /// It may be another plugin: it takes nothing over unless the user says it
    /// is the same one.
    Unproven,
    /// Going back over a version that took nothing over: this one takes nothing
    /// over either, and what was set aside then returns.
    Returned(String),
}

/// Before the new code is there: unless it takes them over, take back what was
/// accepted of `name` and set aside what it holds, and bring back what is the
/// new version's own. `current`, the installed version's record, says at once
/// where that went, so that a rollback finds it even if this process ends
/// midway. Returns what the new version's record is to say.
pub(super) fn hand_over(
    data_dir: &Path,
    name: &str,
    holdings: &Holdings,
    current: Option<&InstallRecord>,
    moves: &mut Moves,
) -> DexResult<Option<String>> {
    if matches!(holdings, Holdings::Kept) {
        return Ok(None);
    }
    Grants::new(&data_dir.join("plugins")).set(name, None)?;
    let folder = set_aside(data_dir, name, moves)?.unwrap_or_default();
    if let Some(current) = current {
        let mut marked = current.clone();
        marked.set_aside = Some(folder.clone());
        InstallRecords::new(data_dir).save(name, &marked)?;
    }
    if let Holdings::Returned(own) = holdings {
        bring_back(data_dir, name, own, moves)?;
    }
    Ok(Some(folder))
}
