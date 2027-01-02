//! What a plugin says about itself for people to read, and the limits on it.
//! Nothing here gives a plugin any right.
//!
//! These texts are printed to terminals and drawn on screen, so none may hold
//! characters that change how the text around it shows.

use super::PluginManifest;
use dexcore::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Longest one-line names: a plugin's name and title, a license.
const MAX_NAME: usize = 64;
/// Longest author.
const MAX_AUTHOR: usize = 100;
/// Longest description and address.
const MAX_LINE: usize = 300;
/// Longest reason for a permission.
const MAX_REASON: usize = 200;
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
    /// A PNG file of the plugin's folder that stands for it.
    pub icon: Option<String>,
    /// PNG files of the plugin's folder that it shows people with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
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

impl PluginManifest {
    /// What a script plugin is told of itself, as `dx.plugin`: what its
    /// manifest says of it and the permissions of the manifest it runs with.
    pub fn told(&self) -> Value {
        let about = &self.about;
        let authors: Vec<Value> = (self.author.iter())
            .map(|name| json!({ "name": name }))
            .chain(about.authors.iter().map(|author| match &author.url {
                Some(url) => json!({ "name": author.name, "url": url }),
                None => json!({ "name": author.name }),
            }))
            .collect();
        let permissions: Vec<&str> = self.held().iter().map(|held| held.name()).collect();
        let mut told = json!({
            "name": self.name,
            "version": self.version,
            "description": self.description,
            "authors": authors,
            "tags": about.tags,
            "metadata": about.metadata,
            "permissions": permissions,
        });
        for (key, value) in [
            ("title", &about.title),
            ("longDescription", &about.long_description),
            ("license", &about.license),
            ("homepage", &about.homepage),
            ("repository", &self.repository),
            ("changelog", &about.changelog),
        ] {
            if let Some(value) = value {
                told[key] = json!(value);
            }
        }
        told
    }
}

impl PluginManifest {
    /// What the manifest says of its plugin, as names and values in the order
    /// they are shown; a long text keeps its lines.
    pub fn claims(&self) -> Vec<(&'static str, String)> {
        let about = &self.about;
        let authors: Vec<String> = (self.author.iter().cloned())
            .chain(about.authors.iter().map(|author| match &author.url {
                Some(url) => format!("{} <{url}>", author.name),
                None => author.name.clone(),
            }))
            .collect();
        let needs = (about.min_dexcord_version.as_ref())
            .map(|version| format!("Dexcord {version} or newer"));
        let mut claims = Vec::new();
        for (label, value) in [
            ("Title", about.title.clone()),
            ("Version", Some(self.version.clone())),
            ("Description", Some(self.description.clone())),
            ("Authors", Some(authors.join(", "))),
            ("License", about.license.clone()),
            ("Homepage", about.homepage.clone()),
            ("Repository", self.repository.clone()),
            ("Tags", Some(about.tags.join(", "))),
            ("Needs", needs),
            ("About", about.long_description.clone()),
            ("Changes", about.changelog.clone()),
        ] {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                claims.push((label, value));
            }
        }
        for (key, value) in &about.metadata {
            // An entry is one line: a key is not checked for line breaks.
            claims.push(("Metadata", printable(&format!("{key} = {value}"))));
        }
        claims
    }
}

/// Whether `c` would change how other text shows: a control character, one
/// that ends a line, or one that changes the reading direction.
pub(crate) fn disturbs(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

/// `text` with what would disturb a terminal written out, to print what a
/// manifest or a setting holds. Line breaks are written out too.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| match disturbs(c) {
            true => c.escape_default().to_string(),
            false => c.to_string(),
        })
        .collect()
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

/// Like [`line`], but in several lines. A carriage return counts only before a
/// line feed: alone it would let text overwrite a line.
fn lines(what: &str, text: &str, most: usize) -> Result<(), String> {
    if text.chars().count() > most {
        return Err(format!("{what} is longer than {most} characters"));
    }
    let plain = text.replace("\r\n", "\n");
    if plain.chars().any(|c| disturbs(c) && c != '\n' && c != '\t') {
        return Err(format!("{what} holds a control character"));
    }
    Ok(())
}

/// The strings of a settings schema or of default values, its keys included.
fn settings_texts(value: &Value) -> Result<(), String> {
    let checked = |text: &str| lines("a setting's text", text, MAX_TEXT);
    match value {
        Value::String(text) => checked(text),
        Value::Array(items) => items.iter().try_for_each(settings_texts),
        Value::Object(object) => object.iter().try_for_each(|(key, value)| {
            line("a setting's name", key, MAX_AUTHOR)?;
            match (key.as_str(), value) {
                // A name shown beside a control is one line.
                ("title", Value::String(title)) => line("a setting's title", title, MAX_AUTHOR),
                _ => settings_texts(value),
            }
        }),
        _ => Ok(()),
    }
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
        line("`main`", &self.main, MAX_AUTHOR)?;
        for value in [&self.settings_schema, &self.default_settings]
            .into_iter()
            .flatten()
        {
            settings_texts(value)?;
        }
        line("the description", &self.description, MAX_LINE)?;
        for reason in self.reasons.values() {
            line("a permission's reason", reason, MAX_REASON)?;
            if reason.trim().is_empty() {
                return Err("a permission's reason says nothing".to_string());
            }
        }
        if let Some(author) = &self.author {
            line("the author", author, MAX_AUTHOR)?;
        }
        if let Some(repository) = &self.repository {
            address("the repository", repository)?;
        }
        let about = &self.about;
        if let Some(icon) = &about.icon {
            if !crate::package::is_file_name(icon) || !icon.ends_with(".png") {
                return Err("`icon` is a .png file in the plugin's folder".to_string());
            }
        }
        if about.images.len() > crate::package::MAX_IMAGES {
            return Err(format!(
                "`images` lists more than {} files",
                crate::package::MAX_IMAGES
            ));
        }
        if !about
            .images
            .iter()
            .all(|image| crate::package::is_image_path(image))
        {
            return Err(
                "`images` are .png files in the plugin's folder, each by its path there with `/`"
                    .to_string(),
            );
        }
        if let Some(title) = &about.title {
            line("the title", title, MAX_NAME)?;
        }
        if let Some(text) = &about.long_description {
            lines("the long description", text, MAX_TEXT)?;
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
            lines("the changelog", text, MAX_TEXT)?;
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
