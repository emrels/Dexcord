//! Plugin manifest and metadata.

mod about;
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
pub use directory::{load_plugins_from_dir, resolve_code_path, LoadedPlugin};
use script::Declared;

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

    /// Required capabilities
    #[serde(default)]
    pub capabilities: Vec<Capability>,

    /// The script of a JavaScript plugin, a file in its folder; `None` for a
    /// WebAssembly component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<String>,

    /// The script API version a script plugin is written for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<u32>,

    /// What a script plugin asks for; its capabilities follow from these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<Permission>,

    /// What it can also do without: the user may refuse these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub optional_permissions: Vec<Permission>,

    /// The author's reason for each permission, by its name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reasons: BTreeMap<String, String>,

    /// Entry point function (WASM export name)
    #[serde(default = "default_entry")]
    pub entry: String,

    /// Explicit component file name inside the plugin directory.
    ///
    /// When omitted the loader tries `plugin.wasm`, `<name>.wasm`, and
    /// `<name_with_underscores>.wasm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm_file: Option<String>,

    /// Minimum Dexcord API version
    #[serde(default = "default_api_version")]
    pub min_api_version: String,

    /// Maximum Dexcord API version (exclusive)
    pub max_api_version: Option<String>,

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

fn default_entry() -> String {
    "init".to_string()
}

fn default_api_version() -> String {
    "0.1.0".to_string()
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

        // The code is a file of the plugin's own folder, and nothing outside.
        if let Some(file) = &self.wasm_file {
            if std::path::Path::new(file).file_name() != Some(file.as_ref()) {
                return Err(DexError::plugin(
                    "`wasm_file` is a file in the plugin's folder",
                ));
            }
        }

        match (&self.main, self.api) {
            (Some(_), declared) => {
                if let Some(why) = api::refusal(declared) {
                    return Err(DexError::plugin(format!("Plugin '{}': {why}", self.name)));
                }
            }
            (None, Some(_)) => {
                return Err(DexError::plugin(
                    "`api` is for a plugin with `main`; a component has min_api_version",
                ));
            }
            (None, None) => {}
        }

        if self.version.is_empty() {
            return Err(DexError::Plugin {
                message: "Plugin version cannot be empty".to_string(),
            });
        }

        if self.entry.is_empty() {
            return Err(DexError::Plugin {
                message: "Plugin entry point cannot be empty".to_string(),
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
        if let Err(e) = semver::Version::parse(&self.min_api_version) {
            return Err(DexError::Plugin {
                message: format!(
                    "min_api_version '{}' is not valid semver: {e}",
                    printable(&self.min_api_version)
                ),
            });
        }
        if let Some(max) = &self.max_api_version {
            if let Err(e) = semver::Version::parse(max) {
                return Err(DexError::Plugin {
                    message: format!(
                        "max_api_version '{}' is not valid semver: {e}",
                        printable(max)
                    ),
                });
            }
        }

        self.check_reasons()?;
        self.check_texts()
    }

    /// Resolve the component export name from the manifest entry.
    ///
    /// Manifests may use a namespaced form (`dexcord_logger::init`) while the
    /// component export is the final segment (`init`).
    pub fn entry_function(&self) -> &str {
        self.entry
            .rsplit("::")
            .next()
            .filter(|segment| !segment.is_empty())
            .unwrap_or("init")
    }

    /// Whether what a script plugin fails with could tell of people, or of
    /// messages it has stored.
    pub fn may_tell_private(&self) -> bool {
        let held = self.held();
        let stored =
            permission::sees_messages(&held) && permission::allows(&held, Permission::Storage);
        let people = permission::allows(&held, Permission::Directory)
            || permission::allows(&held, Permission::ActivityRead);
        stored || people
    }

    /// Check if plugin is compatible with current API version, and with this
    /// Dexcord.
    pub fn is_compatible(&self, api_version: &str) -> bool {
        if let Some(oldest) = &self.about.min_dexcord_version {
            let this = semver::Version::parse(env!("CARGO_PKG_VERSION"));
            let new_enough = semver::Version::parse(oldest)
                .is_ok_and(|oldest| this.is_ok_and(|this| this >= oldest));
            if !new_enough {
                return false;
            }
        }

        let (Ok(api), Ok(min)) = (
            semver::Version::parse(api_version),
            semver::Version::parse(&self.min_api_version),
        ) else {
            return false;
        };

        if api < min {
            return false;
        }

        match &self.max_api_version {
            Some(max) => semver::Version::parse(max)
                .map(|max| api < max)
                .unwrap_or(false),
            None => true,
        }
    }
}
