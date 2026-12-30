//! The files a plugin is made of, and what may be one. Plugins come from
//! strangers: a file's name must not lead out of the plugin's folder, or be
//! one Windows reads as something else.

use crate::manifest::{disturbs, PluginManifest};
use dexcore::{DexError, DexResult};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Most script files a plugin may have.
pub const MAX_SOURCE_FILES: usize = 64;
/// Most its script files may hold together.
pub const MAX_SOURCE_BYTES: u64 = 2 * 1024 * 1024;
/// How many folders deep a file may be.
pub const MAX_DEPTH: usize = 8;
/// Longest name of one file or folder, in bytes.
const MAX_PART: usize = 100;

/// Whether `part` may be one step of a file's path in a plugin.
pub fn is_file_name(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= MAX_PART
        && !part.starts_with('.')
        && !part.ends_with(['.', ' '])
        && !part
            .chars()
            .any(|c| disturbs(c) || "\\/:*?\"<>|".contains(c))
        && !is_device(part)
}

/// Whether Windows takes a file of this name for a device.
fn is_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end_matches(' ');
    let stem = stem.to_ascii_uppercase();
    let numbered = |prefix: &str| {
        (stem.strip_prefix(prefix)).is_some_and(|rest| matches!(rest.as_bytes(), [b'0'..=b'9']))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

/// Whether a folder of this name holds files of a plugin: not what an editor
/// or a package manager keeps there.
pub fn is_plugin_folder(name: &str) -> bool {
    is_file_name(name) && !name.eq_ignore_ascii_case("node_modules")
}

/// Whether a file of this name is code that runs: not a file of types alone.
fn is_script(name: &str) -> bool {
    (name.ends_with(".js") || name.ends_with(".ts")) && !name.ends_with(".d.ts")
}

/// Every script file of the plugin in `folder`, by its path there written with
/// `/`. Links are not followed.
pub fn script_files(folder: &Path) -> DexResult<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    let mut bytes = 0;
    let mut folders = vec![(folder.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = folders.pop() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if is_plugin_folder(&name) && depth < MAX_DEPTH {
                    folders.push((entry.path(), format!("{prefix}{name}/"), depth + 1));
                }
            } else if kind.is_file() && is_file_name(&name) && is_script(&name) {
                bytes += entry.metadata()?.len();
                files.insert(format!("{prefix}{name}"), entry.path());
                if files.len() > MAX_SOURCE_FILES || bytes > MAX_SOURCE_BYTES {
                    return Err(DexError::plugin(format!(
                        "more than {MAX_SOURCE_FILES} script files, or {} MiB of them, in {}",
                        MAX_SOURCE_BYTES >> 20,
                        folder.display()
                    )));
                }
            }
        }
    }
    Ok(files)
}

/// What the script of `manifest`'s plugin in `folder` can import: its other
/// script files. A component has none.
pub fn modules(folder: &Path, manifest: &PluginManifest) -> DexResult<BTreeMap<String, Vec<u8>>> {
    let Some(main) = &manifest.main else {
        return Ok(BTreeMap::new());
    };
    let mut modules = BTreeMap::new();
    for (name, path) in script_files(folder)? {
        if name != *main {
            modules.insert(name, std::fs::read(path)?);
        }
    }
    Ok(modules)
}
