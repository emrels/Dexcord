//! Dexcord native layer: draws Dexcord's interface inside Discord's GPUI
//! renderer on builds that were verified.

#[cfg(windows)]
mod audio;
pub mod builds;
#[cfg(windows)]
pub mod overlay;
pub mod ui;

use builds::{Build, VERIFIED_BUILDS};
use dexcore::{DexError, DexResult};
use std::path::Path;

/// A running Discord binary the native layer knows how to draw into.
#[derive(Debug)]
pub struct NativeLayer {
    pub build: &'static Build,
}

impl NativeLayer {
    /// Identify `discord_path`, refusing any build that has not been verified:
    /// an unverified address must never be patched or called.
    pub fn initialize(discord_path: &Path) -> DexResult<Self> {
        let mut hasher = blake3::Hasher::new();
        hasher.update_reader(std::fs::File::open(discord_path)?)?;
        let hash = hasher.finalize().to_hex().to_string();

        VERIFIED_BUILDS
            .iter()
            .find(|build| build.hash == hash)
            .map(|build| Self { build })
            .ok_or_else(|| DexError::SignatureScan {
                reason: format!("unverified Discord build {}", &hash[..16]),
            })
    }
}
