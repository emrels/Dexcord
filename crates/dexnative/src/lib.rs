//! Dexcord native layer: signature scanning, GPUI FFI, and UI injection.

pub mod gpui;
pub mod scan;
pub mod signatures;
pub mod ui;

use dexcore::{DexError, DexResult};

/// BLAKE3 hashes of the `Discord.exe` builds whose native addresses and call
/// signatures have been verified. Empty until a build passes live validation.
const VERIFIED_BUILDS: &[&str] = &[];

/// Native layer initialization result.
pub struct NativeLayer {
    pub gpui: gpui::GpuiBindings,
    pub signatures: signatures::SignatureDatabase,
}

impl NativeLayer {
    /// Initialize the native layer by scanning Discord binary.
    pub fn initialize(discord_path: &std::path::Path) -> DexResult<Self> {
        require_verified_build(discord_path)?;
        let signatures = signatures::SignatureDatabase::scan(discord_path)?;
        let gpui = gpui::GpuiBindings::resolve(&signatures)?;

        Ok(Self { gpui, signatures })
    }

    /// Check if native layer is compatible with current Discord version.
    pub fn check_compatibility(&self, discord_path: &std::path::Path) -> DexResult<bool> {
        let current = signatures::SignatureDatabase::scan(discord_path)?;
        Ok(self.signatures.matches(&current))
    }
}

/// Refuse any build that has not been verified, before an address is derived
/// from it: an unverified address must never be called.
fn require_verified_build(discord_path: &std::path::Path) -> DexResult<()> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(std::fs::File::open(discord_path)?)?;
    let hash = hasher.finalize().to_hex().to_string();

    if VERIFIED_BUILDS.contains(&hash.as_str()) {
        return Ok(());
    }
    Err(DexError::SignatureScan {
        reason: format!("unverified Discord build {}", &hash[..16]),
    })
}
