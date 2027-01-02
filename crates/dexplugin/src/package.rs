//! The files a plugin is made of, and what may be one. Plugins come from
//! strangers: a file's name must not lead out of the plugin's folder, or be
//! one Windows reads as something else.

mod archive;
mod signature;

use crate::manifest::{disturbs, printable, resolve_code_path, PluginManifest};
use crate::storage::is_storage_file;
use dexcore::{DexError, DexResult};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use archive::{pack, unpack, MAX_ARCHIVE_BYTES, MAX_ENTRIES};
pub use signature::{fingerprint, generate_key, key_fingerprint, signer, SIGNATURE_FILE};

/// What a plugin's folder may say of it beside its code.
const DOCUMENTS: [&str; 4] = ["README.md", "LICENSE", "LICENSE.md", "LICENSE.txt"];
/// Largest of those, and of an icon.
pub const MAX_EXTRA_BYTES: u64 = 256 * 1024;
/// How every PNG file begins.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Most pictures a plugin may list in `images`.
pub const MAX_IMAGES: usize = 16;
/// Largest of those.
pub const MAX_IMAGE_BYTES: u64 = 1024 * 1024;
/// Most they may hold together.
pub const MAX_IMAGES_BYTES: u64 = 4 * 1024 * 1024;
/// Most pixels one may be wide or high: a small file can declare a picture that
/// takes all of Discord's memory to draw.
pub const MAX_IMAGE_SIDE: u32 = 4096;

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
/// or a package manager keeps there, and not one in the place of what a plugin
/// stores.
pub fn is_plugin_folder(name: &str) -> bool {
    is_file_name(name)
        && !name.eq_ignore_ascii_case("node_modules")
        && !is_storage_file(name.as_ref())
}

/// Whether a file of this name is code that runs: not a file of types alone.
pub(crate) fn is_script(name: &str) -> bool {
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

/// Whether a file of this path, written with `/`, can be one of a package.
fn is_packaged(path: &str) -> bool {
    let (folders, name) = match path.rsplit_once('/') {
        Some((folders, name)) => (Some(folders), name),
        None => (None, path),
    };
    if !folders.is_none_or(|folders| folders.split('/').all(is_plugin_folder)) {
        return false;
    }
    is_file_name(name)
        && (is_script(name)
            || name.ends_with(".png")
            || folders.is_none()
                && (name == "dexcord-plugin.toml"
                    || name == SIGNATURE_FILE
                    || DOCUMENTS.contains(&name)))
}

/// Whether a plugin may list this path, written with `/`, in `images`.
pub(crate) fn is_image_path(path: &str) -> bool {
    // No deeper than an archive is unpacked.
    path.ends_with(".png") && path.split('/').count() <= MAX_DEPTH + 1 && is_packaged(path)
}

/// The width and height a PNG file declares in the header it begins with.
fn png_size(content: &[u8]) -> Option<(u32, u32)> {
    let header = content.strip_prefix(PNG)?.get(4..16)?;
    let (kind, size) = header.split_at(4);
    if kind != b"IHDR" {
        return None;
    }
    let (width, height) = size.split_at(4);
    let read = |bytes: &[u8]| bytes.try_into().ok().map(u32::from_be_bytes);
    Some((read(width)?, read(height)?))
}

/// The file at `path`, written with `/`, in `folder`: by its very name at each
/// step, and with no link on the way.
fn own_file(folder: &Path, path: &str) -> Option<PathBuf> {
    let mut at = folder.to_path_buf();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        let entry =
            (std::fs::read_dir(&at).ok()?.flatten()).find(|entry| entry.file_name() == part)?;
        let kind = entry.file_type().ok()?;
        let fits = match parts.peek() {
            Some(_) => kind.is_dir(),
            None => kind.is_file(),
        };
        if !fits {
            return None;
        }
        at = entry.path();
    }
    Some(at)
}

/// What the pictures that the plugin of `manifest` in `folder` lists hold, each
/// by its path there.
pub fn images(folder: &Path, manifest: &PluginManifest) -> DexResult<BTreeMap<String, Vec<u8>>> {
    let mut images = BTreeMap::new();
    let mut bytes = 0;
    for name in &manifest.about.images {
        let refused =
            |why: &str| DexError::plugin(format!("The picture {} {why}", printable(name)));
        let path = own_file(folder, name)
            .ok_or_else(|| refused("is not a file of the plugin's own, by that very name"))?;
        let size = std::fs::metadata(&path)?.len();
        bytes += size;
        if size > MAX_IMAGE_BYTES || bytes > MAX_IMAGES_BYTES {
            return Err(refused("is too large, or the pictures are together"));
        }
        let content = std::fs::read(path)?;
        let (width, height) = png_size(&content).ok_or_else(|| refused("is not a PNG file"))?;
        if width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE {
            return Err(refused("is more than 4096 pixels wide or high"));
        }
        images.insert(name.clone(), content);
    }
    Ok(images)
}

/// The files the plugin of `manifest` in `folder` is made of, each by its path
/// in a package and where it is now: the manifest, the code, its README,
/// license, icon and pictures, and its signature. Nothing else of the folder is part of it.
pub fn package_files(
    folder: &Path,
    manifest: &PluginManifest,
) -> DexResult<Vec<(String, PathBuf)>> {
    let main = &manifest.main;
    let code = resolve_code_path(folder, manifest).ok_or_else(|| {
        DexError::plugin(format!(
            "No script file {main} found: its name is matched exactly, and it may not be a link"
        ))
    })?;
    let mut files = vec![(
        "dexcord-plugin.toml".to_string(),
        folder.join("dexcord-plugin.toml"),
    )];
    files.push((main.clone(), code));
    let others = script_files(folder)?.into_iter();
    files.extend(others.filter(|(name, _)| name != main));
    for name in DOCUMENTS.into_iter().chain([SIGNATURE_FILE]) {
        let path = folder.join(name);
        if path.is_file() {
            extra(name, &path)?;
            files.push((name.to_string(), path));
        }
    }
    if let Some(icon) = &manifest.about.icon {
        let path = folder.join(icon);
        if !extra(icon, &path)?.starts_with(PNG) {
            return Err(DexError::plugin(format!(
                "The icon {icon} is not a PNG file"
            )));
        }
        files.push((icon.clone(), path));
    }
    for name in images(folder, manifest)?.into_keys() {
        if manifest.about.icon.as_deref() != Some(name.as_str()) {
            let path = folder.join(&name);
            files.push((name, path));
        }
    }
    // A link could lead to any file of the author's, which is not to be shared.
    for (name, path) in &files {
        if !std::fs::symlink_metadata(path).is_ok_and(|found| found.is_file()) {
            return Err(DexError::plugin(format!(
                "{} is a link, not a file of the plugin's own",
                printable(name)
            )));
        }
    }
    Ok(files)
}

/// What a file beside the code holds, if it is there and small enough.
fn extra(name: &str, path: &Path) -> DexResult<Vec<u8>> {
    let size = std::fs::metadata(path)
        .map_err(|e| DexError::plugin(format!("Cannot read {name}: {e}")))?
        .len();
    if size > MAX_EXTRA_BYTES {
        return Err(DexError::plugin(format!(
            "{name} is over {} KiB",
            MAX_EXTRA_BYTES >> 10
        )));
    }
    Ok(std::fs::read(path)?)
}

/// What the script of `manifest`'s plugin in `folder` can import: its other
/// script files.
pub fn modules(folder: &Path, manifest: &PluginManifest) -> DexResult<BTreeMap<String, Vec<u8>>> {
    let mut modules = BTreeMap::new();
    for (name, path) in script_files(folder)? {
        if name != manifest.main {
            modules.insert(name, std::fs::read(path)?);
        }
    }
    Ok(modules)
}
