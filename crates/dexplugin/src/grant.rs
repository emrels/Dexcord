//! What the user has accepted of each plugin. A plugin runs only with this.
//! Dexcord keeps it beside the plugins' folders, where neither a plugin's files
//! nor what it stores reach.

use crate::capability::{Capability, Permission};
use crate::manifest::PluginManifest;
use crate::permission;
use crate::settings::replace_file;
use dexcore::DexResult;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const FILE: &str = "plugin-grants.json";

/// What the user accepted of one plugin.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    /// Of a script plugin.
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// Of a compiled one.
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    /// The user said no: nothing runs, and Discord does not ask again.
    #[serde(default)]
    pub refused: bool,
}

impl Grant {
    /// Everything `manifest` asks for but the optional permissions `refused`.
    pub fn of(manifest: &PluginManifest, refused: &[Permission]) -> Self {
        if manifest.main.is_some() {
            Self {
                permissions: manifest.without(refused).held(),
                ..Self::default()
            }
        } else {
            Self {
                capabilities: manifest.capabilities.clone(),
                ..Self::default()
            }
        }
    }

    /// The user's no.
    pub fn no() -> Self {
        Self {
            refused: true,
            ..Self::default()
        }
    }

    /// Whether `manifest` needs `permission`, or a part of it, that was not
    /// accepted: what the user is told apart when asked again.
    pub fn exceeded_by(&self, manifest: &PluginManifest, permission: Permission) -> bool {
        let needed = (manifest.permissions.iter()).any(|needed| needed.includes(permission));
        needed && !permission::allows(&self.permissions, permission)
    }

    /// The manifest `manifest`'s plugin runs with: without the optional
    /// permissions that were not accepted. `None` if it needs more than was,
    /// or nothing was.
    pub fn narrow(&self, manifest: &PluginManifest) -> Option<PluginManifest> {
        if self.refused {
            return None;
        }
        if manifest.main.is_none() {
            let covered = (manifest.capabilities.iter()).all(|c| self.capabilities.contains(c));
            return covered.then(|| manifest.clone());
        }
        let accepted = |wanted: &Permission| permission::allows(&self.permissions, *wanted);
        if !manifest.permissions.iter().all(accepted) {
            return None;
        }
        let refused: Vec<Permission> = (manifest.optional_permissions.iter())
            .filter(|optional| !accepted(optional))
            .copied()
            .collect();
        Some(manifest.without(&refused))
    }
}

/// The grants of the plugins under one folder.
#[derive(Debug, Clone)]
pub struct Grants {
    file: PathBuf,
}

impl Grants {
    pub fn new(plugins_dir: &Path) -> Self {
        Self {
            file: plugins_dir.join(FILE),
        }
    }

    pub fn get(&self, name: &str) -> Option<Grant> {
        self.all().remove(name)
    }

    /// The plugins something is accepted of, by name.
    pub fn accepted(&self) -> Vec<String> {
        let all = self.all().into_iter();
        all.filter(|(_, grant)| !grant.refused)
            .map(|(name, _)| name)
            .collect()
    }

    /// Keep `grant` as what is accepted of `name`; `None` takes it back.
    pub fn set(&self, name: &str, grant: Option<Grant>) -> DexResult<()> {
        let mut all = self.all();
        match grant {
            Some(grant) => {
                all.insert(name.to_string(), grant);
            }
            // Whatever case it is written in: the plugin's folder is the
            // same one to Windows.
            None => {
                let had = all.len();
                all.retain(|granted, _| !granted.eq_ignore_ascii_case(name));
                if all.len() == had {
                    return Ok(());
                }
            }
        }
        replace_file(&self.file, &serde_json::to_string_pretty(&all)?)?;
        Ok(())
    }

    /// Nothing is accepted by a file that cannot be read.
    fn all(&self) -> BTreeMap<String, Grant> {
        let read = match std::fs::read_to_string(&self.file) {
            Ok(content) => serde_json::from_str(&content).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return BTreeMap::new(),
            Err(e) => Err(e.to_string()),
        };
        read.unwrap_or_else(|e| {
            tracing::warn!(
                path = %self.file.display(),
                "No plugin is accepted, the file of grants cannot be read: {e}"
            );
            BTreeMap::new()
        })
    }
}
