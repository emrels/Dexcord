//! What the menu's page about a plugin says.

use dexnative::ui::about_page::Details;
use dexnative::ui::text::TextPainter;
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{printable, PluginManifest};
use dexplugin::record::install_facts;
use std::path::Path;
use tracing::warn;

/// The page of `manifest`'s plugin: how it got here and what runs, and apart
/// from that what it says of itself. `ruler` measures the lines.
pub fn of(
    loader: &PluginLoader,
    data_dir: &Path,
    manifest: &PluginManifest,
    ruler: &TextPainter,
) -> Details {
    let mut known = match loader.get_loaded(&manifest.name) {
        Some(plugin) => install_facts(data_dir, &plugin).unwrap_or_else(|e| {
            warn!("Cannot tell how '{}' was installed: {e}", manifest.name);
            vec![("Installed", "unknown: see Dexcord's log".to_string())]
        }),
        None => Vec::new(),
    };
    let runs = match &manifest.main {
        Some(main) => format!("the script {}", printable(main)),
        None => "compiled code".to_string(),
    };
    known.push(("Runs", runs));
    // A long text keeps its lines; nothing in one may change how others show.
    let claimed: Vec<_> = (manifest.claims().into_iter())
        .map(|(label, value)| {
            let lines: Vec<_> = (value.lines())
                .map(|line| printable(&line.replace('\t', " ")))
                .collect();
            (label, lines.join("\n"))
        })
        .collect();
    Details::new(&manifest.name, &known, &claimed, ruler)
}
