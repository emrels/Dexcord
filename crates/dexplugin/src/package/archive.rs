//! A plugin as one `.zip` file to share. An archive is a stranger's: what it
//! names must stay inside the folder it is unpacked into, and what it holds
//! within limits, whatever it says of itself.

use super::{is_file_name, is_packaged, package_files, signature, MAX_DEPTH, SIGNATURE_FILE};
use crate::manifest::{printable, PluginManifest};
use dexcore::{DexError, DexResult};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Largest archive that is opened, and the most it may come to.
pub const MAX_ARCHIVE_BYTES: u64 = 32 * 1024 * 1024;
/// Most entries an archive may list.
pub const MAX_ENTRIES: usize = 512;

fn unreadable(error: zip::result::ZipError) -> DexError {
    DexError::plugin(format!("Not a plugin archive: {error}"))
}

/// Write the plugin of `manifest` in `folder` to `out`, which must not exist,
/// signed with the key at `key` if one is given. Without one a signature the
/// folder holds has to fit its files.
pub fn pack(
    folder: &Path,
    manifest: &PluginManifest,
    out: &Path,
    key: Option<&Path>,
) -> DexResult<()> {
    let mut files = package_files(folder, manifest)?;
    let signed = match key {
        Some(key) => {
            files.retain(|(name, _)| name != SIGNATURE_FILE);
            // A key named like a script or a document would be shared with it.
            let key_file = std::fs::canonicalize(key).ok();
            let packed = |path: &PathBuf| std::fs::canonicalize(path).ok() == key_file;
            if key_file.is_some() && files.iter().any(|(_, path)| packed(path)) {
                return Err(DexError::plugin(
                    "The signing key is among the files to be packed: keep it out of the plugin's folder",
                ));
            }
            Some(signature::sign(&files, key)?)
        }
        None => {
            signature::signer(&files)?;
            None
        }
    };
    // What could not be unpacked again is not written.
    if let Some((name, _)) = files.iter().find(|(name, _)| !is_packaged(name)) {
        return Err(DexError::plugin(format!(
            "'{}' cannot be a file of a shared plugin",
            printable(name)
        )));
    }
    let written = write(File::create_new(out)?, &files, signed.as_deref());
    if written.is_err() {
        if let Err(e) = std::fs::remove_file(out) {
            tracing::warn!("Failed to remove {}: {e}", out.display());
        }
    }
    written
}

/// Zip `files`, each by its name in the archive, into `file`, and a signature
/// just made with them.
fn write(file: File, files: &[(String, PathBuf)], signature: Option<&[u8]>) -> DexResult<()> {
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut bytes = 0;
    for (name, path) in files {
        let content = std::fs::read(path)?;
        bytes += content.len() as u64;
        if bytes > MAX_ARCHIVE_BYTES {
            return Err(too_large());
        }
        zip.start_file(name.as_str(), options).map_err(unreadable)?;
        zip.write_all(&content)?;
    }
    if let Some(signature) = signature {
        zip.start_file(SIGNATURE_FILE, options)
            .map_err(unreadable)?;
        zip.write_all(signature)?;
    }
    zip.finish().map_err(unreadable)?;
    Ok(())
}

fn too_large() -> DexError {
    DexError::plugin(format!(
        "A plugin may come to {} MiB",
        MAX_ARCHIVE_BYTES >> 20
    ))
}

/// Where `name`, an entry of an archive, goes: `None` if it is left out, and
/// an error if it asks to be somewhere else than inside the folder.
fn place(name: &str) -> DexResult<Option<&str>> {
    let mut hidden = false;
    for part in name.split('/') {
        if is_file_name(part) {
            continue;
        }
        // What tools leave behind, such as `.git`.
        if part.starts_with('.') && part != "." && part != ".." {
            hidden = true;
            continue;
        }
        return Err(DexError::plugin(format!(
            "The archive holds a file no plugin may have: {}",
            printable(name)
        )));
    }
    let deep = name.split('/').count() > MAX_DEPTH + 1;
    Ok((!hidden && !deep && is_packaged(name)).then_some(name))
}

/// Write the plugin's files of `archive` into `folder`, which should be empty.
/// Other files are left out.
pub fn unpack(archive: &Path, folder: &Path) -> DexResult<()> {
    let file = File::open(archive)?;
    if file.metadata()?.len() > MAX_ARCHIVE_BYTES {
        return Err(too_large());
    }
    let mut zip = ZipArchive::new(file).map_err(unreadable)?;
    if zip.len() > MAX_ENTRIES {
        return Err(DexError::plugin(format!(
            "The archive lists more than {MAX_ENTRIES} files"
        )));
    }
    // Of two entries of one name only one is listed: which, the author cannot
    // know.
    if zip.has_duplicate_names() {
        return Err(DexError::plugin("The archive holds a file twice"));
    }
    // Windows takes names that differ in case for one file.
    let mut seen = BTreeSet::new();
    let mut left = MAX_ARCHIVE_BYTES;
    std::fs::create_dir_all(folder)?;
    for at in 0..zip.len() {
        let entry = zip.by_index(at).map_err(unreadable)?;
        if entry.is_dir() {
            continue;
        }
        // Windows PowerShell 5.1 writes the folders of a name with `\`.
        let name = entry.name().map_err(unreadable)?.replace('\\', "/");
        let Some(name) = place(&name)? else {
            continue;
        };
        if !seen.insert(name.to_lowercase()) {
            return Err(DexError::plugin(format!(
                "The archive holds {} twice",
                printable(name)
            )));
        }
        // What the archive says of the size is not taken for it.
        let mut content = Vec::new();
        entry.take(left + 1).read_to_end(&mut content)?;
        left = (left.checked_sub(content.len() as u64)).ok_or_else(too_large)?;
        let file = folder.join(name);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(file, content)?;
    }
    if !folder.join("dexcord-plugin.toml").is_file() {
        return Err(DexError::plugin(
            "The archive has no dexcord-plugin.toml at its top",
        ));
    }
    Ok(())
}
