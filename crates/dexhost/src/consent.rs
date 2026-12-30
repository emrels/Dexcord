//! The questions the menu asks about plugins' permissions, and the answers.

use dexcore::{DexError, DexResult};
use dexnative::ui::consent::{Asked, ConsentRequest};
use dexplugin::capability::{Capability, Permission, RiskLevel};
use dexplugin::grant::Grant;
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::PluginManifest;
use dexplugin::permission::{self, PERMISSIONS};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// How often the plugin folders are looked at for a plugin to ask about.
const LOOK: Duration = Duration::from_secs(2);

/// The question about everything `manifest` asks for. Optional permissions
/// start as they are in `held`, off for a plugin never answered about.
pub fn request(manifest: &PluginManifest, held: Option<&Grant>) -> ConsentRequest {
    let script = manifest.main.is_some();
    let mut asked: Vec<Asked> = (PERMISSIONS.iter())
        .filter(|entry| manifest.held().contains(&entry.permission))
        .map(|entry| Asked {
            name: entry.name.to_string(),
            tells: format!("It can {}.", entry.tells),
            reason: (manifest.reasons.get(entry.name).cloned()).unwrap_or_default(),
            optional: manifest.optional_permissions.contains(&entry.permission),
            on: held.is_some_and(|grant| permission::allows(&grant.permissions, entry.permission)),
            sensitive: matches!(entry.risk, RiskLevel::High | RiskLevel::Critical),
        })
        .collect();
    if !script {
        asked = (manifest.capabilities.iter()).map(compiled).collect();
    }
    let warnings = permission::warnings(&manifest.held());
    ConsentRequest {
        plugin: manifest.name.clone(),
        asked,
        warnings: warnings.into_iter().map(str::to_string).collect(),
    }
}

/// What a compiled plugin's capability is asked as.
fn compiled(capability: &Capability) -> Asked {
    let name = serde_json::to_value(capability).unwrap_or_default();
    Asked {
        name: name.as_str().unwrap_or_default().to_string(),
        tells: format!("Compiled code: {}.", capability.description()),
        reason: String::new(),
        optional: false,
        on: false,
        sensitive: matches!(
            capability,
            Capability::Gateway | Capability::Rest | Capability::Native
        ),
    }
}

/// Exactly what a question showed and the user allowed.
pub fn grant(manifest: &PluginManifest, granted: &[String]) -> Grant {
    let permissions: Vec<Permission> = (PERMISSIONS.iter())
        .filter(|entry| granted.iter().any(|name| name == entry.name))
        .map(|entry| entry.permission)
        .collect();
    let capabilities = (manifest.capabilities.iter())
        .filter(|capability| granted.contains(&compiled(capability).name))
        .copied()
        .collect();
    match manifest.main {
        Some(_) => Grant {
            permissions,
            ..Grant::default()
        },
        None => Grant {
            capabilities,
            ..Grant::default()
        },
    }
}

/// Give or take back one optional permission of a plugin that is allowed.
pub fn set_permission(
    loader: &PluginLoader,
    plugin: &str,
    name: &str,
    held: bool,
) -> DexResult<()> {
    let entry = PERMISSIONS.iter().find(|entry| entry.name == name);
    let (Some(entry), Some(mut grant)) = (entry, loader.granted(plugin)) else {
        return Err(DexError::plugin("nothing to change"));
    };
    let wanted = entry.permission;
    if held {
        grant.permissions.push(wanted);
    } else {
        grant.permissions.retain(|given| !given.overlaps(wanted));
    }
    loader.change(plugin, grant)
}

/// The plugin folders under `data_dir`, read afresh.
pub fn read_plugins(data_dir: &Path) -> DexResult<PluginLoader> {
    let loader = PluginLoader::new(
        data_dir.join("plugins"),
        data_dir.join("builtin-plugins"),
        false,
    )?;
    loader.load_all()?;
    Ok(loader)
}

/// The questions waiting on the user, by plugin name.
pub fn waiting(loader: &PluginLoader) -> Vec<ConsentRequest> {
    let mut manifests = loader.plugins();
    manifests.sort_by(|a, b| a.name.cmp(&b.name));
    (manifests.iter())
        .filter(|manifest| loader.awaits_answer(&manifest.name))
        .map(|manifest| request(manifest, loader.granted(&manifest.name).as_ref()))
        .collect()
}

/// When the files that decide what is asked last changed.
fn stamp(data_dir: &Path) -> Vec<(std::path::PathBuf, Option<SystemTime>)> {
    let mut stamp = Vec::new();
    for dir in ["plugins", "builtin-plugins"] {
        let dir = data_dir.join(dir);
        let grants = dir.join("plugin-grants.json");
        let entries = std::fs::read_dir(&dir).into_iter().flatten().flatten();
        let manifests = entries.map(|entry| entry.path().join("dexcord-plugin.toml"));
        for file in manifests.chain([grants]) {
            if let Ok(metadata) = file.metadata() {
                stamp.push((file, metadata.modified().ok()));
            }
        }
    }
    stamp.sort();
    stamp
}

/// Ask about every plugin that awaits an answer, now and as plugins are
/// installed or changed, until Discord closes.
pub fn follow(data_dir: std::path::PathBuf, changed: Arc<dyn Fn(PluginLoader) + Send + Sync>) {
    let mut seen = None;
    loop {
        let now = stamp(&data_dir);
        if seen.as_ref() != Some(&now) {
            match read_plugins(&data_dir) {
                Ok(loader) => {
                    changed(loader);
                    seen = Some(now);
                }
                Err(e) => tracing::warn!("Cannot read the plugins: {e}"),
            }
        }
        std::thread::sleep(LOOK);
    }
}
