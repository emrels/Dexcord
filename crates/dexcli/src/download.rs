//! Where a plugin comes from: a folder or `.zip` here, or the address its
//! author publishes it at. An address is fetched over HTTPS only, has to hold
//! what has the given SHA-256, and no more than an archive may be.

use crate::plugin_install::{install_from, Staging};
use crate::plugin_update::{prepare_update_from, PendingUpdate};
use dexcore::{DexError, DexResult};
use dexplugin::manifest::{printable, PluginManifest};
use dexplugin::package::MAX_ARCHIVE_BYTES;
use dexplugin::record::sha256_hex;
use reqwest::{Client, ClientBuilder, Url};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What a download is made with: HTTPS alone, redirects included, and a user
/// agent that says no more than which program asks.
pub fn download_client() -> ClientBuilder {
    Client::builder()
        .user_agent("dexcord")
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
}

/// A plugin that is to be installed or to replace one.
pub enum Source {
    /// A folder or a `.zip` on this computer.
    Here(PathBuf),
    /// An archive that was fetched and checked.
    Fetched(Download),
}

/// A fetched archive, removed when dropped.
pub struct Download {
    staging: Staging,
    address: String,
}

impl Download {
    fn file(&self) -> PathBuf {
        self.staging.path().join("download.zip")
    }
}

impl Source {
    /// What `given`, a path or an address, names. With `sha256` a `.zip` has to
    /// have that hash; an address is not fetched without one.
    pub async fn locate(
        data_dir: &Path,
        client: &Client,
        given: &str,
        sha256: Option<&str>,
    ) -> DexResult<Self> {
        let sha256 = sha256.map(expected_hash).transpose()?;
        if given.contains("://") {
            let sha256 = sha256.ok_or_else(|| {
                DexError::plugin("Give the SHA-256 the author publishes: --sha256 <hash>")
            })?;
            return fetch(data_dir, client, given, &sha256)
                .await
                .map(Self::Fetched);
        }
        let path = PathBuf::from(given);
        if !path.exists() {
            return Err(DexError::plugin(format!(
                "'{}' does not exist",
                printable(given)
            )));
        }
        if let Some(sha256) = sha256 {
            if !path.is_file() {
                return Err(DexError::plugin("A SHA-256 is of a .zip, not a folder"));
            }
            expect(&file_hash(&path)?, &sha256)?;
        }
        Ok(Self::Here(path))
    }

    /// Install it: [`crate::install_plugin`].
    pub fn install(&self, data_dir: &Path) -> DexResult<PluginManifest> {
        match self {
            Self::Here(path) => crate::install_plugin(data_dir, path),
            Self::Fetched(download) => install_from(data_dir, &download.file(), &download.address),
        }
    }

    /// Make it ready to replace the installed one: [`crate::prepare_update`].
    pub fn prepare_update(&self, data_dir: &Path) -> DexResult<Option<PendingUpdate>> {
        match self {
            Self::Here(path) => crate::prepare_update(data_dir, path),
            Self::Fetched(download) => {
                prepare_update_from(data_dir, &download.file(), &download.address)
            }
        }
    }
}

/// `sha256` as it is compared: 64 hexadecimal digits.
fn expected_hash(sha256: &str) -> DexResult<String> {
    let sha256 = sha256.trim().to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(DexError::plugin(
            "A SHA-256 is 64 hexadecimal digits, as the author publishes it",
        ));
    }
    Ok(sha256)
}

fn expect(found: &str, expected: &str) -> DexResult<()> {
    if found == expected {
        return Ok(());
    }
    Err(DexError::plugin(format!(
        "This is not the file that was expected: its SHA-256 is {found}"
    )))
}

/// The SHA-256 of a file no larger than a plugin's archive may be.
pub fn file_hash(file: &Path) -> DexResult<String> {
    if std::fs::metadata(file)?.len() > MAX_ARCHIVE_BYTES {
        return Err(too_large());
    }
    Ok(sha256_hex(&std::fs::read(file)?))
}

fn too_large() -> DexError {
    DexError::plugin(format!(
        "A plugin's archive is at most {} MiB",
        MAX_ARCHIVE_BYTES / (1024 * 1024)
    ))
}

/// Fetch the archive at `address` and check it against `sha256`.
async fn fetch(
    data_dir: &Path,
    client: &Client,
    address: &str,
    sha256: &str,
) -> DexResult<Download> {
    let url = Url::parse(address).map_err(|e| DexError::plugin(format!("Not an address: {e}")))?;
    if url.scheme() != "https" {
        return Err(DexError::plugin("A plugin is fetched over https only"));
    }
    // It is recorded and shown.
    if !url.username().is_empty() || url.password().is_some() {
        return Err(DexError::plugin("The address may not hold a password"));
    }
    let failed = |e: reqwest::Error| DexError::plugin(format!("Cannot fetch the plugin: {e}"));
    let mut response = client.get(url.clone()).send().await.map_err(failed)?;
    if !response.status().is_success() {
        return Err(DexError::plugin(format!(
            "Cannot fetch the plugin: the server answered {}",
            response.status()
        )));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_ARCHIVE_BYTES)
    {
        return Err(too_large());
    }
    // What the server says of the length is not taken for it.
    let mut content = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if content.len() as u64 + chunk.len() as u64 > MAX_ARCHIVE_BYTES {
            return Err(too_large());
        }
        content.extend_from_slice(&chunk);
    }
    expect(&sha256_hex(&content), sha256)?;
    let download = Download {
        staging: Staging::new(data_dir)?,
        address: url.into(),
    };
    std::fs::write(download.file(), content)?;
    Ok(download)
}
