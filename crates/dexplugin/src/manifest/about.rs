//! What a plugin says about itself for people to read, and the limits on it.
//! Nothing here gives a plugin any right.
//!
//! These texts are printed to terminals and drawn on screen, so none may hold
//! characters that change how the text around it shows.

use super::PluginManifest;
use dexcore::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Longest one-line names: a plugin's name and title, a license.
const MAX_NAME: usize = 64;
/// Longest author.
const MAX_AUTHOR: usize = 100;
/// Longest description and address.
const MAX_LINE: usize = 300;
/// Longest long description and changelog.
const MAX_TEXT: usize = 8000;
/// Most authors and tags.
const MAX_AUTHORS: usize = 8;
const MAX_TAGS: usize = 8;
const MAX_TAG: usize = 24;
/// Most bytes of `[metadata]` as JSON.
const MAX_METADATA: usize = 8 * 1024;

/// The optional fields of a manifest that describe the plugin.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct About {
    /// The name shown to people; `name` stays what the plugin is known by.
    pub title: Option<String>,
    /// More than `description` says, in as many lines as it takes.
    pub long_description: Option<String>,
    /// Everyone who wrote it, beside or instead of `author`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<Author>,
    pub license: Option<String>,
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub changelog: Option<String>,
    /// The oldest Dexcord the plugin runs on.
    pub min_dexcord_version: Option<String>,
    /// The plugin's own values, which Dexcord only hands on.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub name: String,
    pub url: Option<String>,
}

/// Whether `c` would change how other text shows: a control character, or one
/// that turns the reading direction around.
fn disturbs(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn line(what: &str, text: &str, most: usize) -> Result<(), String> {
    if text.chars().count() > most {
        return Err(format!("{what} is longer than {most} characters"));
    }
    if text.chars().any(disturbs) {
        return Err(format!("{what} holds a control character"));
    }
    Ok(())
}

fn lines(what: &str, text: &str) -> Result<(), String> {
    let kept: String = text
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\t'))
        .collect();
    line(what, &kept, MAX_TEXT)
}

fn address(what: &str, url: &str) -> Result<(), String> {
    line(what, url, MAX_LINE)?;
    if url.starts_with("https://") || url.starts_with("http://") {
        Ok(())
    } else {
        Err(format!("{what} is not a web address"))
    }
}

/// Whether `value` holds a date, which TOML has and JSON does not.
fn dated(value: &Value) -> bool {
    match value {
        Value::Object(object) => {
            object.keys().any(|key| key.starts_with("$__toml")) || object.values().any(dated)
        }
        Value::Array(items) => items.iter().any(dated),
        _ => false,
    }
}

impl PluginManifest {
    /// Check the texts a manifest holds for people.
    pub(super) fn check_texts(&self) -> DexResult<()> {
        self.texts().map_err(|why| {
            // The name is not yet known to be harmless.
            let name: String = self.name.escape_debug().take(MAX_NAME).collect();
            DexError::plugin(format!("Plugin '{name}': {why}"))
        })
    }

    fn texts(&self) -> Result<(), String> {
        line("the name", &self.name, MAX_NAME)?;
        line("the description", &self.description, MAX_LINE)?;
        if let Some(author) = &self.author {
            line("the author", author, MAX_AUTHOR)?;
        }
        if let Some(repository) = &self.repository {
            address("the repository", repository)?;
        }
        let about = &self.about;
        if let Some(title) = &about.title {
            line("the title", title, MAX_NAME)?;
        }
        if let Some(text) = &about.long_description {
            lines("the long description", text)?;
        }
        if about.authors.len() > MAX_AUTHORS {
            return Err(format!("more than {MAX_AUTHORS} authors"));
        }
        for author in &about.authors {
            line("an author", &author.name, MAX_AUTHOR)?;
            if let Some(url) = &author.url {
                address("an author's url", url)?;
            }
        }
        if let Some(license) = &about.license {
            line("the license", license, MAX_NAME)?;
        }
        if let Some(homepage) = &about.homepage {
            address("the homepage", homepage)?;
        }
        if about.tags.len() > MAX_TAGS {
            return Err(format!("more than {MAX_TAGS} tags"));
        }
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if let Some(tag) = about
            .tags
            .iter()
            .find(|tag| tag.is_empty() || tag.len() > MAX_TAG || !tag.chars().all(plain))
        {
            return Err(format!(
                "the tag \"{}\" is not up to {MAX_TAG} small letters, digits and -",
                tag.escape_debug()
            ));
        }
        if let Some(text) = &about.changelog {
            lines("the changelog", text)?;
        }
        if let Some(version) = &about.min_dexcord_version {
            semver::Version::parse(version)
                .map_err(|_| "min_dexcord_version is not valid semver".to_string())?;
        }
        let size = serde_json::to_vec(&about.metadata).map_or(usize::MAX, |json| json.len());
        if size > MAX_METADATA {
            return Err("[metadata] is larger than 8 KiB".to_string());
        }
        if about.metadata.values().any(dated) {
            return Err("[metadata] holds a date; write it as text".to_string());
        }
        Ok(())
    }
}
