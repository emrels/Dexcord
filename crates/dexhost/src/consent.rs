//! The questions the menu asks about plugins' permissions, and the answers.

use dexcore::{DexError, DexResult};
use dexnative::ui::consent::{Asked, ConsentRequest};
use dexplugin::capability::{Capability, Permission, RiskLevel};
use dexplugin::grant::Grant;
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::PluginManifest;
use dexplugin::permission::{self, PERMISSIONS};
use std::path::{Path, PathBuf};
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
            needs: (entry.permission == Permission::MessagesKeep)
                .then(|| Permission::MessagesRead.name().to_string()),
            added: held.is_some_and(|grant| grant.exceeded_by(manifest, entry.permission)),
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
        needs: None,
        added: false,
        sensitive: matches!(
            capability,
            Capability::Gateway | Capability::Rest | Capability::Native
        ),
    }
}

/// Exactly what a question showed and the user allowed.
pub fn grant(manifest: &PluginManifest, granted: &[String]) -> Grant {
    let mut permissions: Vec<Permission> = (PERMISSIONS.iter())
        .filter(|entry| granted.iter().any(|name| name == entry.name))
        .map(|entry| entry.permission)
        .collect();
    permission::prune(&mut permissions);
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
    if held {
        grant.permissions.push(entry.permission);
        permission::prune(&mut grant.permissions);
    } else {
        permission::take_back(&mut grant.permissions, entry.permission);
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

/// How many folders deep a plugin's files are looked at.
const DEPTH: u32 = 8;

/// Add the files under `dir` to `files`. Links to folders are not followed.
fn below(dir: &Path, depth: u32, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        match folder && depth > 0 {
            true => below(&entry.path(), depth - 1, files),
            false => files.push(entry.path()),
        }
    }
}

/// When the files the menu's rows are made of last changed. What a plugin
/// stores is left out: it changes as the plugin runs.
fn stamp(data_dir: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let inside = |dir: &Path| {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).collect::<Vec<_>>()
    };
    let mut files = inside(&data_dir.join("plugin-settings"));
    files.extend(inside(&data_dir.join("plugin-records")));
    for dir in ["plugins", "builtin-plugins"] {
        for path in inside(&data_dir.join(dir)) {
            match path.is_dir() {
                true => below(&path, DEPTH, &mut files),
                false => files.push(path),
            }
        }
    }
    files.retain(|file| !file.ends_with("storage.json"));
    let mut stamp: Vec<_> = (files.into_iter())
        .map(|file| {
            let changed = file.metadata().and_then(|metadata| metadata.modified());
            (file, changed.ok())
        })
        .collect();
    stamp.sort();
    stamp
}

/// Ask about every plugin that awaits an answer, now and as plugins are
/// installed or changed, until Discord closes.
pub fn follow(data_dir: PathBuf, changed: impl Fn(PluginLoader)) {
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
