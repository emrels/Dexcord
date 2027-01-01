//! What tells one version of a plugin apart from another, said before one
//! takes the other's place.

use dexplugin::manifest::{printable, PluginManifest};
use dexplugin::package;
use dexplugin::record::InstallRecord;
use semver::Version;
use std::path::Path;

pub(super) const EDITED: &str =
    "Its installed files were edited; they are kept as the previous version";

/// Everyone a manifest says wrote the plugin.
fn authors(manifest: &PluginManifest) -> String {
    let others = manifest.about.authors.iter().map(|author| &author.name);
    let names: Vec<String> = manifest
        .author
        .iter()
        .chain(others)
        .map(|name| printable(name))
        .collect();
    if names.is_empty() {
        "not named".to_string()
    } else {
        names.join(", ")
    }
}

/// Whether what was installed from `before` may be followed by what comes from
/// `now` without a word: the same path or address, or another release of the
/// same GitHub repository.
pub fn same_place(before: &str, now: &str) -> bool {
    fn place(source: &str) -> &str {
        source
            .strip_prefix("https://github.com/")
            .and_then(|path| path.split_once("/releases/download/"))
            .map_or(source, |(repository, _)| repository)
    }
    place(before) == place(now)
}

/// What to say where the installed version was signed with `before` and the
/// new one is not.
pub(super) fn other_signer(before: Option<&str>, now: Option<&str>) -> Option<String> {
    let before = before?;
    let was = package::fingerprint(before);
    match now {
        Some(now) if now == before => None,
        Some(now) => Some(format!(
            "It was signed with the key {was}, and this version with {}",
            package::fingerprint(now)
        )),
        None => Some(format!(
            "It was signed with the key {was}, and this version is not signed"
        )),
    }
}

/// What tells that `new` may not be the plugin that is installed in `target`,
/// or that replacing it loses something.
pub(super) fn differences(
    target: &Path,
    installed: Option<&PluginManifest>,
    record: Option<&InstallRecord>,
    new: &PluginManifest,
    source: &str,
) -> Vec<String> {
    let mut found = Vec::new();
    match record {
        None => found.push("It was not installed by Dexcord".to_string()),
        Some(record) if !same_place(&record.source, source) => found.push(format!(
            "It was installed from {}",
            printable(&record.source)
        )),
        Some(_) => {}
    }
    let Some(installed) = installed else {
        found.push("The installed manifest cannot be read".to_string());
        return found;
    };
    if record.is_some_and(|record| record.changed(target, installed)) {
        found.push(EDITED.to_string());
    }
    let (before, now) = (authors(installed), authors(new));
    if before != now {
        found.push(format!("Its author was {before}, and is now {now}"));
    }
    if installed.repository != new.repository {
        let named = |repository: &Option<String>| {
            repository
                .as_deref()
                .map_or_else(|| "not named".to_string(), printable)
        };
        found.push(format!(
            "Its repository was {}, and is now {}",
            named(&installed.repository),
            named(&new.repository)
        ));
    }
    if let (Ok(installed), Ok(new)) = (
        Version::parse(&installed.version),
        Version::parse(&new.version),
    ) {
        if new < installed {
            found.push("This version is older than the installed one".to_string());
        }
    }
    found
}
