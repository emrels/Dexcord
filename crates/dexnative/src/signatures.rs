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

        // Find .text section for code scanning
        let text_section = find_text_section(&pe, &data);

        // Scan for gateway registry
        if let Some((text_data, text_base)) = text_section {
            if let Some(addr) = scan_gateway_registry(text_data, text_base)? {
                db.gateway_registry = Some(addr);
                info!("Found gateway registry at 0x{:X}", addr);
            } else {
                warn!("Gateway registry not found");
            }

            // Scan for UI registries
            let ui_regs = scan_ui_registries(text_data, text_base)?;
            for (name, addr) in ui_regs {
                info!("Found UI registry '{}' at 0x{:X}", name, addr);
                db.ui_registries.insert(name, addr);
            }

            // Scan for GPUI functions
            let gpui_fns = scan_gpui_functions(text_data, text_base)?;
            for (name, addr) in gpui_fns {
                info!("Found GPUI function '{}' at 0x{:X}", name, addr);
                db.gpui_functions.insert(name, addr);
            }
        } else {
            warn!(".text section not found, skipping signature scans");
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

/// Find the .text section in the PE.
fn find_text_section<'a>(pe: &PE, data: &'a [u8]) -> Option<(&'a [u8], usize)> {
    for section in &pe.sections {
        let name = std::str::from_utf8(&section.name)
            .unwrap_or("")
            .trim_end_matches('\0');
        if name == ".text" {
            let start = section.pointer_to_raw_data as usize;
            let end = start + section.size_of_raw_data as usize;
            if end <= data.len() {
                let base = section.virtual_address as usize + pe.image_base;
                return Some((&data[start..end], base));
            }
        }
    }
    None
}

/// Extract version from PE resources or binary.
fn extract_version(_pe: &PE, data: &[u8]) -> DexResult<String> {
    // Goblin 0.9 doesn't expose resources directly.
    // TODO: Implement resource parsing from sections
    // For now, use hash-based version
    Ok(format!("phoenix-{}", &blake3::hash(data).to_hex()[..8]))
}

/// Scan for gateway event registry.
/// Searches for known event name strings and follows references to find the registry.
fn scan_gateway_registry(text_data: &[u8], text_base: usize) -> DexResult<Option<usize>> {
    // Known Discord Gateway event names (from Discord API documentation)
    const GATEWAY_EVENTS: &[&str] = &[
        "MESSAGE_CREATE",
        "MESSAGE_UPDATE",
        "MESSAGE_DELETE",
        "MESSAGE_DELETE_BULK",
        "CHANNEL_CREATE",
        "CHANNEL_UPDATE",
        "CHANNEL_DELETE",
        "GUILD_CREATE",
        "GUILD_UPDATE",
        "GUILD_DELETE",
        "READY",
        "RESUMED",
        "USER_UPDATE",
        "PRESENCE_UPDATE",
        "VOICE_STATE_UPDATE",
        "TYPING_START",
    ];

    // Search for event name strings in .text section
    for event in GATEWAY_EVENTS {
        if let Some(offset) = find_string_in_section(text_data, event) {
            debug!(
                "Found gateway event string '{}' at offset 0x{:X}",
                event, offset
            );
            // The registry is likely referenced near these strings
            // Look for references to this string (relative addresses)
            if let Some(reg_addr) = find_registry_near_string(text_data, text_base, offset) {
                return Ok(Some(reg_addr));
            }
        }
    }

    debug!("Gateway registry scan: no event strings found");
    Ok(None)
}

/// Find a string in the section data.
fn find_string_in_section(data: &[u8], needle: &str) -> Option<usize> {
    let needle_bytes = needle.as_bytes();
    data.windows(needle_bytes.len())
        .position(|window| window == needle_bytes)
}

/// Find registry structure near a string reference.
/// Looks for lea/rip-relative instructions that reference the string.
fn find_registry_near_string(
    text_data: &[u8],
    text_base: usize,
    string_offset: usize,
) -> Option<usize> {
    // Search backwards from the string for code that references it
    // In x64, RIP-relative addressing: lea reg, [rip + offset]
    // The offset is a 32-bit signed integer at instruction + 3 (for lea) or similar

    let search_start = string_offset.saturating_sub(200);
    let search_end = string_offset.min(text_data.len());

    for i in search_start..search_end {
        if i + 7 <= text_data.len() {
            // Look for: lea reg, [rip + rel32] (48 8D 05 xx xx xx xx for rax, or 48 8D 0D for rcx, etc.)
            // Or: mov reg, [rip + rel32] (48 8B 05 xx xx xx xx)
            if text_data[i] == 0x48 && (text_data[i + 1] == 0x8D || text_data[i + 1] == 0x8B) {
                // Check modrm byte for RIP-relative ([rip + disp32])
                let modrm = text_data[i + 2];
                if modrm & 0xC7 == 0x05 {
                    // mod=00, rm=101 -> RIP-relative
                    let disp = i32::from_le_bytes([
                        text_data[i + 3],
                        text_data[i + 4],
                        text_data[i + 5],
                        text_data[i + 6],
                    ]);
                    let instr_addr = text_base + i;
                    let target_addr = (instr_addr as i64 + 7 + disp as i64) as usize;

                    // Check if this instruction targets our string
                    if target_addr == text_base + string_offset {
                        // Found a reference! The registry might be in a nearby data structure.
                        // Look for a pointer array or structure nearby
                        if let Some(reg) = find_registry_structure(text_data, text_base, i) {
                            return Some(reg);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Find registry structure near a code reference.
fn find_registry_structure(
    _text_data: &[u8],
    text_base: usize,
    ref_offset: usize,
) -> Option<usize> {
    // Search for a pointer array or structure in .rdata or nearby
    // This is a heuristic - in practice, the registry is often a global static
    // For now, return the address of the referencing instruction as a hint
    Some(text_base + ref_offset)
}

/// Scan for GPUI UI registries.
/// Searches for known UI registry names and patterns.
fn scan_ui_registries(text_data: &[u8], text_base: usize) -> DexResult<HashMap<String, usize>> {
    let mut registries = HashMap::new();

    // Known UI registry names in Discord/GPUI
    const UI_REGISTRIES: &[&str] = &[
        "switcher",
        "chat_bar",
        "context_menu",
        "profile_popout",
        "modal",
        "toast",
        "tooltip",
        "dropdown",
    ];

    for name in UI_REGISTRIES {
        if let Some(offset) = find_string_in_section(text_data, name) {
            debug!(
                "Found UI registry string '{}' at offset 0x{:X}",
                name, offset
            );
            if let Some(reg_addr) = find_registry_near_string(text_data, text_base, offset) {
                registries.insert(name.to_string(), reg_addr);
            }
        }
    }

    Ok(registries)
}

/// Scan for GPUI function pointers.
/// Searches for known GPUI function names and patterns.
fn scan_gpui_functions(text_data: &[u8], text_base: usize) -> DexResult<HashMap<String, usize>> {
    let mut functions = HashMap::new();

    // Known GPUI function names (from GPUI source / Rekindle analysis)
    const GPUI_FUNCTIONS: &[&str] = &[
        "div_new",
        "div_into_any_element",
        "interactivity_new",
        "str_into_shared_string",
        "SharedString::new",
        "SharedString::from",
        "Element::new",
        "AnyElement::new",
        "px",
        "rem",
        "flex",
        "size",
        "absolute",
        "relative",
    ];

    for name in GPUI_FUNCTIONS {
        if let Some(offset) = find_string_in_section(text_data, name) {
            debug!(
                "Found GPUI function string '{}' at offset 0x{:X}",
                name, offset
            );
            if let Some(fn_addr) = find_function_near_string(text_data, text_base, offset) {
                functions.insert(name.to_string(), fn_addr);
            }
        }
    }

    Ok(functions)
}

/// Find function entry point near a string reference.
fn find_function_near_string(
    text_data: &[u8],
    text_base: usize,
    string_offset: usize,
) -> Option<usize> {
    // Search for function prologue near the string reference
    // x64 function prologue: push rbp; mov rbp, rsp (55 48 89 E5)
    // Or: sub rsp, imm (48 83 EC xx) or similar

    let search_start = string_offset.saturating_sub(500);
    let search_end = (string_offset + 100).min(text_data.len());

    for i in search_start..search_end.saturating_sub(4) {
        // Look for common function prologues
        if text_data[i] == 0x55
            && text_data[i + 1] == 0x48
            && text_data[i + 2] == 0x89
            && text_data[i + 3] == 0xE5
        {
            // push rbp; mov rbp, rsp
            return Some(text_base + i);
        }
        if text_data[i] == 0x48 && text_data[i + 1] == 0x83 && text_data[i + 2] == 0xEC {
            // sub rsp, imm8
            return Some(text_base + i);
        }
        if text_data[i] == 0x48 && text_data[i + 1] == 0x81 && text_data[i + 2] == 0xEC {
            // sub rsp, imm32
            return Some(text_base + i);
        }
    }
    None
}
