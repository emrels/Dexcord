//! Plugin manifest and metadata.

mod about;
mod declared;
mod directory;
mod script;

use crate::api;
use crate::capability::{Capability, Permission};
use crate::permission;
use dexcore::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;

pub(crate) use about::disturbs;
pub use about::{printable, About, Author};
use declared::Declared;
pub use directory::{load_plugins_from_dir, resolve_code_path, LoadedPlugin};

/// Plugin manifest (dexcord-plugin.toml).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    /// Plugin name (unique identifier)
    pub name: String,

    /// Semantic version
    pub version: String,

    /// Human-readable description
    pub description: String,

    /// What else the plugin says about itself.
    #[serde(flatten)]
    pub about: About,

    /// Author name
    pub author: Option<String>,

    /// Repository URL
    pub repository: Option<String>,

    /// What the permissions need of the host; not written in a manifest.
    #[serde(default)]
    pub capabilities: Vec<Capability>,

    /// The plugin's script, a `.js` or `.ts` file in its folder.
    #[serde(default)]
    pub main: String,

    /// The script API version the plugin is written for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<u32>,

    /// What the plugin asks for; its capabilities follow from these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<Permission>,

    /// What it can also do without: the user may refuse these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub optional_permissions: Vec<Permission>,

    /// The author's reason for each permission, by its name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reasons: BTreeMap<String, String>,

    /// Plugin-specific settings schema (JSON Schema)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings_schema: Option<serde_json::Value>,

    /// Version of the settings layout. Raise it when stored settings must be
    /// migrated to match a new schema.
    #[serde(default = "default_settings_version")]
    pub settings_version: u32,

    /// Default settings values
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_settings: Option<serde_json::Value>,

    /// Whether plugin is enabled by default
    #[serde(default = "default_true")]
    pub enabled_by_default: bool,
}

fn default_true() -> bool {
    true
}

fn default_settings_version() -> u32 {
    1
}

/// Whether `name` may name a plugin, whose folder and files are named for it.
pub fn is_plugin_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    !name.is_empty() && name.chars().all(plain)
}

/// Largest manifest that is read. A manifest comes with a stranger's plugin, and
/// parsing one takes many times its size in memory.
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;

/// The definition of the API script plugins are written against.
pub const API_DEFINITION: &str = include_str!("../api/dexcord.d.ts");

impl PluginManifest {
    /// Load manifest from a directory (reads dexcord-plugin.toml).
    pub fn load_from_dir(dir: &std::path::Path) -> DexResult<Self> {
        let manifest_path = dir.join("dexcord-plugin.toml");
        if !manifest_path.exists() {
            return Err(DexError::Plugin {
                message: format!("Manifest not found: {}", manifest_path.display()),
            });
        }

        let mut bytes = Vec::new();
        let file = std::fs::File::open(&manifest_path)?;
        // One byte more than may be, so that a longer one shows.
        let size = file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes)?;
        if size as u64 > MAX_MANIFEST_BYTES {
            return Err(DexError::plugin(format!(
                "Manifest is over {} KiB",
                MAX_MANIFEST_BYTES >> 10
            )));
        }
        let content =
            String::from_utf8(bytes).map_err(|_| DexError::plugin("Manifest is not UTF-8 text"))?;
        // A parse error quotes the file, which may hold anything.
        let unread = |e: toml::de::Error| {
            let lines: Vec<_> = e.to_string().lines().map(printable).collect();
            DexError::plugin(format!("Manifest is not valid: {}", lines.join("\n")))
        };
        // Another API version may have permissions and settings this one cannot
        // read: say so before reading them.
        let written: script::Written = toml::from_str(&content).map_err(unread)?;
        written.check_api()?;
        let mut manifest: PluginManifest = toml::from_str(&content).map_err(unread)?;
        manifest.take_permissions()?;
        let declared: Declared = toml::from_str(&content).map_err(unread)?;
        manifest.declare_settings(declared.settings)?;
        Ok(manifest)
    }

    /// Validate manifest.
    pub fn validate(&self) -> DexResult<()> {
        if self.name.is_empty() {
            return Err(DexError::Plugin {
                message: "Plugin name cannot be empty".to_string(),
            });
        }
        if !is_plugin_name(&self.name) {
            return Err(DexError::plugin(format!(
                "Plugin name '{}' may hold letters, digits, - and _",
                self.name.escape_debug()
            )));
        }

        if let Some(why) = api::refusal(self.api) {
            return Err(DexError::plugin(format!("Plugin '{}': {why}", self.name)));
        }

        if self.version.is_empty() {
            return Err(DexError::Plugin {
                message: "Plugin version cannot be empty".to_string(),
            });
        }

        // Validate semantic versions up front so compatibility checks are meaningful.
        if let Err(e) = semver::Version::parse(&self.version) {
            return Err(DexError::Plugin {
                message: format!(
                    "Plugin version '{}' is not valid semver: {e}",
                    printable(&self.version)
                ),
            });
        }
        self.check_reasons()?;
        self.check_texts()
    }

    /// Whether what a script plugin fails with could tell of people, or of
    /// messages or names it has stored.
    pub fn may_tell_private(&self) -> bool {
        let held = self.held();
        let seen =
            permission::sees_messages(&held) || permission::allows(&held, Permission::ViewUsers);
        let stored = seen && permission::allows(&held, Permission::Storage);
        let people = permission::allows(&held, Permission::Directory)
            || permission::allows(&held, Permission::ActivityRead);
        stored || people
    }

    /// Whether this Dexcord is new enough for the plugin.
    pub fn is_compatible(&self) -> bool {
        let Some(oldest) = &self.about.min_dexcord_version else {
            return true;
        };
        let this = semver::Version::parse(env!("CARGO_PKG_VERSION"));
        semver::Version::parse(oldest).is_ok_and(|oldest| this.is_ok_and(|this| this >= oldest))
    }
}
