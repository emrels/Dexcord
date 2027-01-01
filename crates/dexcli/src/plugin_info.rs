//! What `plugin info` prints of an installed plugin, and which plugins a search
//! of `plugin list` shows.

use crate::{install_lines, permission_lines, state_word};
use dexcore::DexResult;
use dexplugin::fields::{plain, FieldKind};
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{printable, PluginManifest};
use std::path::Path;

/// Width of a field's label, as `install_lines` and `permission_lines` pad theirs.
const LABEL: usize = 13;
/// Most columns a printed line takes: a terminal carries a longer one on from
/// its left edge, where a plugin's text would pass for a line of Dexcord's.
const WIDTH: usize = 80;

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
    let claimed = lines.len();
    lines.push("What Dexcord knows:".to_string());
    lines.push(field("State:", state_word(loader, name)));
    if let Some(loaded) = loader.get_loaded(name) {
        lines.extend(install_lines(data_dir, &loaded)?);
    }
    lines.push(field("Runs:", &format!("the script {}", plugin.main)));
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
        match &setting.kind {
            FieldKind::List(entries) => {
                let count = entries.len();
                lines.push(field(
                    "Setting:",
                    &format!("{key}: a list of {count} ({label})"),
                ));
                for (at, entry) in entries.iter().enumerate() {
                    lines.push(field("", &format!("{}. {entry}", at + 1)));
                }
            }
            FieldKind::Choice { options, .. } => {
                let options: Vec<_> = options.iter().map(plain).collect();
                let options = options.join(", ");
                let line = format!("{key} = {value} ({label}; one of {options})");
                lines.push(field("Setting:", &line));
            }
            _ => lines.push(field("Setting:", &format!("{key} = {value} ({label})"))),
        }
    }
    // Every line may hold text of the plugin's author.
    let lines = (lines.into_iter().enumerate())
        .flat_map(|(at, line)| {
            let under = if at < claimed { 2 + LABEL } else { LABEL };
            wrapped(printable(&line), under)
        })
        .collect();
    Ok(Some(lines))
}

/// `line` in parts that fit the terminal, all but the first indented by
/// `indent`, broken at a space where one allows it.
fn wrapped(mut line: String, indent: usize) -> Vec<String> {
    let mut parts = Vec::new();
    loop {
        let mut used = 0;
        // Past the Latin letters a character may take two columns.
        let over = line.char_indices().find(|(_, c)| {
            used += if *c < '\u{300}' { 1 } else { 2 };
            used > WIDTH
        });
        let Some((end, _)) = over else {
            parts.push(line);
            return parts;
        };
        let at = line[..end].rfind(' ').filter(|at| *at > indent);
        let at = at.unwrap_or(end);
        let rest = line[at..].trim_start();
        let next = (!rest.is_empty()).then(|| format!("{:indent$}{rest}", ""));
        line.truncate(at);
        parts.push(line.trim_end().to_string());
        match next {
            Some(next) => line = next,
            None => return parts,
        }
    }
}

/// Whether a search for `query` shows the plugin: its name, its title or one
/// of its tags holds it, however either is capitalized.
pub fn matches_search(plugin: &PluginManifest, query: &str) -> bool {
    let query = folded(query);
    std::iter::once(&plugin.name)
        .chain(&plugin.about.title)
        .chain(&plugin.about.tags)
        .any(|text| folded(text).contains(&query))
}

/// `text` without capitals. `İ`, `I`, `ı` and `i` are searched as one letter.
fn folded(text: &str) -> String {
    let lower = text.to_lowercase();
    // `İ` becomes `i` with a combining dot.
    lower.replace('\u{307}', "").replace('\u{131}', "i")
}

fn field(label: &str, value: &str) -> String {
    format!("{label:LABEL$}{value}")
}

/// The fields of the manifest that describe the plugin.
fn claims(plugin: &PluginManifest) -> Vec<String> {
    let mut lines = Vec::new();
    for (label, value) in plugin.claims() {
        // A long text keeps its lines, each under its own label's column.
        for (at, text) in value.lines().enumerate() {
            let label = match at {
                0 => format!("{label}:"),
                _ => String::new(),
            };
            lines.push(field(&label, &text.replace('\t', " ")));
        }
    }
    lines
}
