//! Discord builds whose addresses and layouts were verified on the real binary.
//!
//! A build is identified by the BLAKE3 hash of `Discord.exe`, so an update
//! never inherits another build's addresses.

/// Addresses (relative to the module base) needed to draw inside one build.
#[derive(Debug)]
pub struct Build {
    pub version: &'static str,
    pub hash: &'static str,
    /// `Window::draw`, which runs once per frame.
    pub draw: usize,
    /// First bytes of `draw`, checked before it is patched.
    pub draw_prologue: [u8; 16],
    /// `Scene::insert_primitive`.
    pub insert_primitive: usize,
    pub insert_prologue: [u8; 16],
}

pub const VERIFIED_BUILDS: &[Build] = &[Build {
    version: "2.0.102170",
    hash: "fa8f548f406bbd7cae866d4c906e487738d8b76a476d1ff2a1d4fcb9e580a8eb",
    draw: 0x0b98_bbf0,
    draw_prologue: [
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0x58,
    ],
    insert_primitive: 0x0b8c_84a0,
    insert_prologue: [
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x50, 0x01,
        0x00,
    ],
}];
