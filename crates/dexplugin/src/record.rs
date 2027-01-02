//! What Dexcord itself saw when it installed a plugin: where it came from, what
//! was installed and what it asked for then. Dexcord writes it outside the
//! plugin's folder, where neither the plugin's files nor what it stores reach.

use crate::capability::{Capability, Permission};
use crate::manifest::{is_plugin_name, printable, resolve_code_path, LoadedPlugin, PluginManifest};
use crate::package;
use dexcore::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::warn;

/// The record written when a plugin is installed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallRecord {
    /// The folder it was installed from.
    pub source: String,
    pub version: String,
    /// [`content_hash`] of what was installed.
    pub hash: String,
    /// Seconds since 1970.
    pub installed: u64,
    /// What it asked for then.
    pub permissions: Vec<Permission>,
    /// What it asked for then and can do without.
    #[serde(default)]
    pub optional_permissions: Vec<Permission>,
    pub capabilities: Vec<Capability>,
    /// The public key what was installed is signed with, if it is.
    #[serde(default)]
    pub signer: Option<String>,
    /// Set where this version did not take over the settings, stored data and
    /// grants held under its name: the folder under `plugin-set-aside/<name>/`
    /// those went to.
    #[serde(default)]
    pub set_aside: Option<String>,
}

impl InstallRecord {
    /// The record of `manifest`'s plugin, installed now from `source` into
    /// `folder`.
    pub fn new(source: &Path, folder: &Path, manifest: &PluginManifest) -> DexResult<Self> {
        let installed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let source = std::path::absolute(source)?;
        Ok(Self {
            source: source.display().to_string(),
            version: manifest.version.clone(),
            hash: content_hash(folder, manifest)?,
            installed,
            permissions: manifest.permissions.clone(),
            optional_permissions: manifest.optional_permissions.clone(),
            capabilities: manifest.capabilities.clone(),
            signer: package::signer(&package::package_files(folder, manifest)?)?,
            set_aside: None,
        })
    }

    /// Whether what is in `folder` is no longer what was installed: the
    /// manifest, the code or a picture differs, or cannot be read.
    pub fn changed(&self, folder: &Path, manifest: &PluginManifest) -> bool {
        content_hash(folder, manifest).map_or(true, |hash| hash != self.hash)
    }
}

/// What Dexcord knows of how `plugin` got here, as names and values that are
/// safe to show.
pub fn install_facts(
    data_dir: &Path,
    plugin: &LoadedPlugin,
) -> DexResult<Vec<(&'static str, String)>> {
    let Some(record) = record_of(data_dir, plugin)? else {
        return Ok(vec![("Installed", "not by Dexcord".to_string())]);
    };
    let changed = if record.changed(&plugin.path, &plugin.manifest) {
        "yes: its manifest, code or pictures differ"
    } else {
        "no"
    };
    let source = printable(&record.source);
    let mut facts = vec![
        (
            "Installed",
            format!("{} from {source}", day(record.installed)),
        ),
        ("Changed", changed.to_string()),
    ];
    if let Some(key) = &record.signer {
        let key = package::fingerprint(key);
        facts.push(("Signed", format!("with the key {key}")));
    }
    Ok(facts)
}

/// Whether `plugin` is where `install` put it and is no longer what was
/// installed then. The user is told of it; it runs all the same.
pub fn changed_since_install(data_dir: &Path, plugin: &LoadedPlugin) -> bool {
    match record_of(data_dir, plugin) {
        Ok(record) => record.is_some_and(|r| r.changed(&plugin.path, &plugin.manifest)),
        Err(e) => {
            warn!("Cannot tell whether {} changed: {e}", plugin.manifest.name);
            false
        }
    }
}

/// The record of how `plugin` was installed, if Dexcord installed it.
fn record_of(data_dir: &Path, plugin: &LoadedPlugin) -> DexResult<Option<InstallRecord>> {
    let name = &plugin.manifest.name;
    let record = InstallRecords::new(data_dir).load(name)?;
    // A record tells of the folder `install` made, not of another plugin of
    // the same name, such as a built-in one.
    Ok(record.filter(|_| plugin.path == data_dir.join("plugins").join(name)))
}

/// SHA-256, in hexadecimal, of what Dexcord runs of the plugin in `folder`: its
/// manifest, its code, the files that code can import and its pictures. What a plugin stores
/// is not part of it.
pub fn content_hash(folder: &Path, manifest: &PluginManifest) -> DexResult<String> {
    let code = resolve_code_path(folder, manifest)
        .ok_or_else(|| DexError::plugin(format!("No code in {}", folder.display())))?;
    let mut hash = Sha256::new();
    // The length first, so that no two sets of files read alike.
    let mut add = |content: &[u8]| {
        hash.update((content.len() as u64).to_le_bytes());
        hash.update(content);
    };
    for file in [folder.join("dexcord-plugin.toml"), code] {
        add(&std::fs::read(file)?);
    }
    let images = package::images(folder, manifest)?;
    for (name, content) in (package::modules(folder, manifest)?.into_iter()).chain(images) {
        add(name.as_bytes());
        add(&content);
    }
    Ok(hex(&hash.finalize()))
}

/// SHA-256 of `content`, in hexadecimal.
pub fn sha256_hex(content: &[u8]) -> String {
    hex(&Sha256::digest(content))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The records under a data directory, one file for each plugin.
#[derive(Debug, Clone)]
pub struct InstallRecords {
    dir: PathBuf,
}

impl InstallRecords {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("plugin-records"),
        }
    }

    /// The records kept of uninstalled plugins, so that what is left of one
    /// can be told to be another's.
    pub fn of_removed(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("plugin-removed-records"),
        }
    }

    /// The file of `name`'s record, if `name` may name a file.
    fn file(&self, name: &str) -> DexResult<PathBuf> {
        if !is_plugin_name(name) {
            return Err(DexError::plugin("not a plugin name"));
        }
        Ok(self.dir.join(format!("{name}.json")))
    }

    /// `None` for a plugin Dexcord did not install, such as one copied in.
    pub fn load(&self, name: &str) -> DexResult<Option<InstallRecord>> {
        match std::fs::read(self.file(name)?) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| DexError::plugin(format!("Unreadable record of {name}: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, name: &str, record: &InstallRecord) -> DexResult<()> {
        let file = self.file(name)?;
        let json = serde_json::to_vec_pretty(record)
            .map_err(|e| DexError::plugin(format!("Cannot write the record of {name}: {e}")))?;
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(file, json)?;
        Ok(())
    }

    pub fn remove(&self, name: &str) -> DexResult<()> {
        match std::fs::remove_file(self.file(name)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

/// The date `seconds` after 1970 falls on, in UTC, as `2026-12-30`.
fn day(seconds: u64) -> String {
    // Howard Hinnant's civil_from_days, for years that start in March.
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let of_era = days % 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_based = (5 * of_year + 2) / 153;
    let day = of_year - (153 * march_based + 2) / 5 + 1;
    let month = if march_based < 10 {
        march_based + 3
    } else {
        march_based - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
