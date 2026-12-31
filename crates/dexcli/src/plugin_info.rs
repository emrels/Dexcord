//! What `plugin info` prints of an installed plugin, and which plugins a search
//! of `plugin list` shows.

use crate::{install_lines, permission_lines, state_word};
use dexcore::DexResult;
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{printable, PluginManifest};
use std::path::Path;

/// Width of a field's label, as `install_lines` and `permission_lines` pad theirs.
const LABEL: usize = 13;

/// Lines about the plugin `name`, `None` without one. What its manifest says
/// comes first, indented and marked as its own claim; what Dexcord knows comes
/// last, so that it is what stays on the screen.
pub fn info_lines(
    loader: &PluginLoader,
    data_dir: &Path,
    name: &str,
) -> DexResult<Option<Vec<String>>> {
    let Some(plugin) = loader.get(name) else {
        return Ok(None);
    };
    let mut lines = vec![field("Name:", &plugin.name)];
    lines.push("What the plugin says of itself (Dexcord does not check it):".to_string());
    lines.extend(claims(&plugin).into_iter().map(|line| format!("  {line}")));
    lines.push("What Dexcord knows:".to_string());
    lines.push(field("State:", state_word(loader, name)));
    if let Some(loaded) = loader.get_loaded(name) {
        lines.extend(install_lines(data_dir, &loaded)?);
    }
    match &plugin.main {
        Some(main) => lines.push(field("Runs:", &format!("the script {}", printable(main)))),
        None => {
            let may: Vec<_> = (plugin.capabilities.iter())
                .map(|capability| format!("{capability:?}"))
                .collect();
            lines.push(field(
                "Runs:",
                &format!("compiled code with {}", may.join(", ")),
            ));
        }
    }
    lines.extend(permission_lines(&plugin));
    if let Some(running) = loader.accepted(name) {
        for refused in (plugin.optional_permissions.iter())
            .filter(|p| !running.optional_permissions.contains(p))
        {
            lines.push(field("Refused:", refused.name()));
        }
    }
    let values = loader.runtime_settings(name);
    for setting in loader.setting_fields(name) {
        let value = values.get(&setting.key).map_or("", String::as_str);
        let (key, label) = (&setting.key, &setting.label);
        let told = format!("{key} = {} ({label})", printable(value));
        lines.push(field("Setting:", &told));
    }
    Ok(Some(lines))
}

/// Whether a search for `query` shows the plugin: its name, its title or one
/// of its tags holds it, however either is capitalized.
pub fn matches_search(plugin: &PluginManifest, query: &str) -> bool {
    let query = query.to_lowercase();
    std::iter::once(&plugin.name)
        .chain(&plugin.about.title)
        .chain(&plugin.about.tags)
        .any(|text| text.to_lowercase().contains(&query))
}

fn field(label: &str, value: &str) -> String {
    format!("{label:LABEL$}{value}")
}

/// The fields of the manifest that describe the plugin.
fn claims(plugin: &PluginManifest) -> Vec<String> {
    let about = &plugin.about;
    let mut lines = Vec::new();
    let authors: Vec<String> = (plugin.author.iter().cloned())
        .chain(about.authors.iter().map(|author| match &author.url {
            Some(url) => format!("{} <{url}>", author.name),
            None => author.name.clone(),
        }))
        .collect();
    let tags = about.tags.join(", ");
    let needs =
        (about.min_dexcord_version.as_ref()).map(|version| format!("Dexcord {version} or newer"));
    for (label, value) in [
        ("Title:", about.title.as_deref()),
        ("Version:", Some(plugin.version.as_str())),
        ("Description:", Some(plugin.description.as_str())),
        (
            "Authors:",
            Some(authors.join(", ").as_str()).filter(|a| !a.is_empty()),
        ),
        ("License:", about.license.as_deref()),
        ("Homepage:", about.homepage.as_deref()),
        ("Repository:", plugin.repository.as_deref()),
        ("Tags:", Some(tags.as_str()).filter(|t| !t.is_empty())),
        ("Needs:", needs.as_deref()),
        ("About:", about.long_description.as_deref()),
        ("Changes:", about.changelog.as_deref()),
    ] {
        // A long text keeps its lines, each under its own label's column.
        for (at, text) in value.into_iter().flat_map(str::lines).enumerate() {
            let label = if at == 0 { label } else { "" };
            lines.push(field(label, &printable(&text.replace('\t', " "))));
        }
    }
    for (key, value) in &about.metadata {
        let told = format!("{key} = {value}");
        lines.push(field("Metadata:", &printable(&told)));
    }
    lines
}
