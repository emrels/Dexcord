//! Signature scanning for Discord Phoenix binaries.

use dexcore::{DexError, DexResult};
use goblin::pe::PE;
use std::collections::HashMap;
use std::path::Path;
use tracing::{debug, info, warn};

/// Database of discovered signatures and offsets.
#[derive(Debug, Clone, Default)]
pub struct SignatureDatabase {
    /// Gateway event registry address
    pub gateway_registry: Option<usize>,

    /// GPUI UI registry addresses
    pub ui_registries: HashMap<String, usize>,

    /// GPUI function pointers
    pub gpui_functions: HashMap<String, usize>,

    /// Binary hash for version detection
    pub binary_hash: String,

    /// Discord version string
    pub version: String,
}

impl SignatureDatabase {
    /// Scan a Discord binary for signatures.
    pub fn scan(path: &Path) -> DexResult<Self> {
        info!("Scanning Discord binary: {}", path.display());

        let data = std::fs::read(path)?;
        let binary_hash = blake3::hash(&data).to_hex().to_string();

        let pe = PE::parse(&data).map_err(|e| DexError::SignatureScan {
            reason: format!("PE parse failed: {e}"),
        })?;

        let mut db = Self {
            binary_hash: binary_hash.clone(),
            ..Default::default()
        };

        // Extract version from binary
        db.version = extract_version(&pe, &data)?;

        // Scan for gateway registry
        if let Some(addr) = scan_gateway_registry(&pe, &data)? {
            db.gateway_registry = Some(addr);
            info!("Found gateway registry at 0x{:X}", addr);
        } else {
            warn!("Gateway registry not found");
        }

        // Scan for UI registries
        let ui_regs = scan_ui_registries(&pe, &data)?;
        for (name, addr) in ui_regs {
            info!("Found UI registry '{}' at 0x{:X}", name, addr);
            db.ui_registries.insert(name, addr);
        }

        // Scan for GPUI functions
        let gpui_fns = scan_gpui_functions(&pe, &data)?;
        for (name, addr) in gpui_fns {
            info!("Found GPUI function '{}' at 0x{:X}", name, addr);
            db.gpui_functions.insert(name, addr);
        }

        Ok(db)
    }

    /// Check if this database matches another (same version).
    pub fn matches(&self, other: &SignatureDatabase) -> bool {
        self.binary_hash == other.binary_hash
    }

    /// Get a gateway registry address.
    pub fn gateway_registry(&self) -> Option<usize> {
        self.gateway_registry
    }

    /// Get a UI registry address.
    pub fn ui_registry(&self, name: &str) -> Option<usize> {
        self.ui_registries.get(name).copied()
    }

    /// Get a GPUI function address.
    pub fn gpui_function(&self, name: &str) -> Option<usize> {
        self.gpui_functions.get(name).copied()
    }
}

/// Extract version from PE resources or binary.
fn extract_version(_pe: &PE, data: &[u8]) -> DexResult<String> {
    // Goblin 0.9 doesn't expose resources directly.
    // TODO: Implement resource parsing from sections
    // For now, use hash-based version
    Ok(format!("phoenix-{}", &blake3::hash(data).to_hex()[..8]))
}

/// Scan for gateway event registry.
/// Looks for patterns similar to Sunbird's phoenix-sigs.
fn scan_gateway_registry(_pe: &PE, _data: &[u8]) -> DexResult<Option<usize>> {
    // TODO: Implement actual signature scanning
    // This is a placeholder - real implementation would:
    // 1. Find .text section
    // 2. Search for known byte patterns (signatures)
    // 3. Follow references to find registry structure
    // 4. Validate by checking for known event names (MESSAGE_CREATE, etc.)

    debug!("Gateway registry scan not yet implemented");
    Ok(None)
}

/// Scan for GPUI UI registries.
fn scan_ui_registries(_pe: &PE, _data: &[u8]) -> DexResult<HashMap<String, usize>> {
    // TODO: Implement UI registry scanning
    // Look for: switcher registry, chat bar registry, context menu registry,
    // profile popout registry, modal registry

    debug!("UI registry scan not yet implemented");
    Ok(HashMap::new())
}

/// Scan for GPUI function pointers.
fn scan_gpui_functions(_pe: &PE, _data: &[u8]) -> DexResult<HashMap<String, usize>> {
    // TODO: Implement GPUI function scanning
    // Look for: div_new, div_into_any_element, interactivity_new,
    // str_into_shared_string, SharedString constructors

    debug!("GPUI function scan not yet implemented");
    Ok(HashMap::new())
}
