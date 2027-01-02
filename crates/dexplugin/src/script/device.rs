//! What a script has done on this computer, outside Discord: text on the
//! clipboard, a link opened, a file saved. Each takes a press of one of its
//! own buttons, and a press allows one.
//!
//! What is allowed is decided here, before [`Device`] is asked to do it.

use std::sync::Arc;

/// Longest link opened.
const MAX_LINK: usize = 2048;
/// Longest name of a saved file, in characters.
const MAX_NAME: usize = 100;
/// What a saved file may be: text that opening does not run. Not `csv`, whose
/// cells a spreadsheet runs as formulas.
const KINDS: &[&str] = &["txt", "md", "json", "log"];
/// What `spotify:` links may name.
const SPOTIFY: &[&str] = &[
    "track", "album", "artist", "playlist", "episode", "show", "user",
];

/// One thing to do, already found to be allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceAction {
    /// Put the text on the clipboard.
    Copy(String),
    /// Open the link with what Windows opens such links with.
    Open(String),
    /// Ask the user where to save a file, offering this name.
    Save { name: String, text: String },
}

/// What carries the actions out.
pub trait Device: std::fmt::Debug + Send + Sync {
    /// Do it for the plugin of this name. Why not, in words that name no path
    /// or user.
    fn perform(&self, plugin: &str, action: &DeviceAction) -> Result<(), String>;
}

pub type SharedDevice = Arc<dyn Device>;

/// Where nothing can be done, as when a plugin is only being checked.
#[derive(Debug)]
pub(crate) struct NoDevice;

impl Device for NoDevice {
    fn perform(&self, _: &str, _: &DeviceAction) -> Result<(), String> {
        Err("this Dexcord cannot do that here".to_string())
    }
}

/// Refuse a link that is not one of the kinds opened, or that what opens it
/// could read as more than a link.
pub(crate) fn check_link(link: &str) -> Result<(), String> {
    if link.len() > MAX_LINK {
        return Err(format!("a link has at most {MAX_LINK} characters"));
    }
    // Quotes, spaces and the like can end the argument the program that opens
    // the link is given.
    let plain = |c: char| c.is_ascii_graphic() && !"\"<>\\^`{|}".contains(c);
    if !link.chars().all(plain) {
        return Err("a link is written percent-encoded, without spaces or quotes".to_string());
    }
    let web = |link: &str, scheme: &str| {
        let Some(rest) = link.strip_prefix(scheme) else {
            return false;
        };
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        // A name before the host reads as the host to a person.
        !host.is_empty() && !host.contains('@')
    };
    let spotify = link.strip_prefix("spotify:").is_some_and(|rest| {
        rest.split_once(':').is_some_and(|(kind, id)| {
            SPOTIFY.contains(&kind)
                && !id.is_empty()
                && id.chars().all(|c| c.is_ascii_alphanumeric())
        })
    });
    let steam = link
        .strip_prefix("steam://openurl/")
        .is_some_and(|page| web(page, "https://"));
    if web(link, "https://") || web(link, "http://") || spotify || steam {
        return Ok(());
    }
    Err("only https, http, spotify: and steam://openurl/https:// links are opened".to_string())
}

/// Refuse a name that is not a plain file name of a kind that is saved.
pub(crate) fn check_name(name: &str) -> Result<(), String> {
    let refused = || {
        Err(format!(
            "a file name is plain letters, digits, spaces and - _ ( ) ., ending in .{}",
            KINDS.join(", .")
        ))
    };
    let plain = |c: char| c.is_alphanumeric() || " -_.()".contains(c);
    if name.chars().count() > MAX_NAME || !name.chars().all(plain) {
        return refused();
    }
    let Some((stem, kind)) = name.rsplit_once('.') else {
        return refused();
    };
    let edges = |c: char| c == '.' || c == ' ';
    if stem.is_empty() || name.starts_with(edges) || name.ends_with(edges) {
        return refused();
    }
    if !is_saved_kind(kind) || reserved(name) {
        return refused();
    }
    Ok(())
}

/// Whether a file of this extension may be saved.
pub fn is_saved_kind(kind: &str) -> bool {
    KINDS.contains(&kind.to_ascii_lowercase().as_str())
}

/// Whether Windows takes `name` for a device, whatever follows its first dot.
fn reserved(name: &str) -> bool {
    let first = name.split('.').next().unwrap_or_default().trim_end();
    let first = first.to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str()) {
        return true;
    }
    let port = first
        .strip_prefix("COM")
        .or_else(|| first.strip_prefix("LPT"));
    port.is_some_and(|number| number.chars().count() == 1 && number.chars().all(char::is_numeric))
}
