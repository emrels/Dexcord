//! Whether installed plugins have newer releases on GitHub. It only looks:
//! nothing is downloaded or installed.

use dexcore::{DexError, DexResult};
use dexplugin::manifest::PluginManifest;
use semver::Version;
use serde::Deserialize;
use std::collections::hash_map::{Entry, HashMap};
use std::time::Duration;

/// Where releases are asked for.
pub const GITHUB_API: &str = "https://api.github.com";

/// What the check found out about one plugin.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateStatus {
    Available {
        latest: Version,
        /// The release page.
        url: String,
    },
    UpToDate,
    /// The manifest names no GitHub repository.
    NoRepository,
    /// The repository has no published release, or none that is a version.
    NoRelease,
    Failed(String),
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// Owner and name of a `https://github.com/<owner>/<name>` URL. Anything else
/// is refused, so a manifest cannot direct the request elsewhere.
pub fn github_repository(url: &str) -> Option<(&str, &str)> {
    let path = url.strip_prefix("https://github.com/")?;
    let path = path.strip_suffix('/').unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    let plain = |part: &str, extra: &[char]| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(&c))
    };
    (plain(owner, &['-']) && plain(name, &['-', '_', '.'])).then_some((owner, name))
}

/// The version a release tag such as `v1.2.0` names.
fn version_of(tag: &str) -> Option<Version> {
    Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

/// Check every plugin against the latest release of its repository, asking
/// `api` once per repository. Results are in the order of `plugins`.
pub async fn check_updates(
    plugins: &[PluginManifest],
    api: &str,
) -> DexResult<Vec<(String, UpdateStatus)>> {
    // GitHub refuses requests without a user agent; this one says no more
    // than which program asks.
    let client = reqwest::Client::builder()
        .user_agent("dexcord")
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| DexError::config(format!("Cannot check for updates: {e}")))?;

    let mut asked: HashMap<(&str, &str), Result<Option<Version>, String>> = HashMap::new();
    let mut results = Vec::new();
    for plugin in plugins {
        let repository = plugin.repository.as_deref().and_then(github_repository);
        let Some((owner, name)) = repository else {
            results.push((plugin.name.clone(), UpdateStatus::NoRepository));
            continue;
        };
        let answer = match asked.entry((owner, name)) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(slot) => {
                let url = format!("{api}/repos/{owner}/{name}/releases/latest");
                slot.insert(latest_release(&client, &url).await)
            }
        };
        let status = match answer {
            Err(reason) => UpdateStatus::Failed(reason.clone()),
            Ok(None) => UpdateStatus::NoRelease,
            Ok(Some(latest)) => match Version::parse(&plugin.version) {
                Ok(current) if *latest > current => UpdateStatus::Available {
                    latest: latest.clone(),
                    url: format!("https://github.com/{owner}/{name}/releases/latest"),
                },
                _ => UpdateStatus::UpToDate,
            },
        };
        results.push((plugin.name.clone(), status));
    }
    Ok(results)
}

async fn latest_release(client: &reqwest::Client, url: &str) -> Result<Option<Version>, String> {
    let response = client.get(url).send().await.map_err(|e| e.to_string())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let release: Release = response
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(version_of(&release.tag_name))
}

/// Log the plugins that have a newer release.
pub async fn log_updates(plugins: Vec<PluginManifest>) {
    match check_updates(&plugins, GITHUB_API).await {
        Ok(results) => {
            for (name, status) in results {
                match status {
                    UpdateStatus::Available { latest, url } => {
                        tracing::info!(plugin = %name, %latest, %url, "Plugin update available");
                    }
                    UpdateStatus::Failed(reason) => {
                        tracing::warn!(plugin = %name, "Update check failed: {reason}");
                    }
                    _ => {}
                }
            }
        }
        Err(e) => tracing::warn!("{e}"),
    }
}

/// Print one line per plugin for `plugin updates`.
pub async fn print_updates(mut plugins: Vec<PluginManifest>) -> DexResult<()> {
    if plugins.is_empty() {
        println!("No plugins installed.");
        return Ok(());
    }
    plugins.sort_by(|a, b| a.name.cmp(&b.name));
    for (name, status) in check_updates(&plugins, GITHUB_API).await? {
        match status {
            UpdateStatus::Available { latest, url } => {
                println!("  {name}: {latest} is available at {url}")
            }
            UpdateStatus::UpToDate => println!("  {name}: up to date"),
            UpdateStatus::NoRepository => println!("  {name}: no GitHub repository"),
            UpdateStatus::NoRelease => println!("  {name}: no release published"),
            UpdateStatus::Failed(reason) => println!("  {name}: check failed: {reason}"),
        }
    }
    Ok(())
}
