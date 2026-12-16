//! Dexcord native layer: signature scanning, GPUI FFI, and UI injection.

pub mod gpui;
pub mod scan;
pub mod signatures;

use dexcore::DexResult;

/// Native layer initialization result.
pub struct NativeLayer {
    pub gpui: gpui::GpuiBindings,
    pub signatures: signatures::SignatureDatabase,
}

impl NativeLayer {
    /// Initialize the native layer by scanning Discord binary.
    pub fn initialize(discord_path: &std::path::Path) -> DexResult<Self> {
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
