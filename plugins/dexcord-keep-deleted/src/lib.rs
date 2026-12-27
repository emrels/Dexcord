//! A deleted message stays where it was, on a red background: the deletion is
//! kept from Discord, and a style rule marks the message.
//!
//! It remembers message ids only, never what a message said, and only until
//! Discord is closed. Marking needs the native layer: in safe mode a deleted
//! message stays but looks like any other.

#![no_std]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use serde_json::{json, Value};

#[global_allocator]
static ALLOC: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

mod generated {
    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}

use generated::dexcord::plugin::ui;
use generated::{export, Guest};

/// The most messages marked at once, which is the most rules a scene may hold;
/// past it the oldest mark goes.
const KEPT: usize = 256;
static DELETED: [AtomicU64; KEPT] = [const { AtomicU64::new(0) }; KEPT];
static NEXT: AtomicUsize = AtomicUsize::new(0);
const RED: &str = "#da373c4d";

fn keep(id: u64) {
    if DELETED.iter().any(|kept| kept.load(Relaxed) == id) {
        return;
    }
    DELETED[NEXT.fetch_add(1, Relaxed) % KEPT].store(id, Relaxed);
}

fn draw() {
    let styles: Vec<Value> = DELETED
        .iter()
        .map(|kept| kept.load(Relaxed))
        .filter(|id| *id != 0)
        .map(|id| json!({ "target": { "message": id.to_string() }, "background": RED }))
        .collect();
    ui::set_scene(&json!({ "styles": styles }).to_string());
}

/// The ids a deletion names, or nothing if `payload` is something else.
fn deleted_ids(payload: &str) -> Vec<u64> {
    // Most events are not deletions; do not parse those.
    if !payload.contains("MESSAGE_DELETE") {
        return Vec::new();
    }
    let event: Value = serde_json::from_str(payload).unwrap_or_default();
    let id = |value: &Value| value.as_str().and_then(|id| id.parse().ok());
    match event["t"].as_str() {
        Some("MESSAGE_DELETE") => id(&event["d"]["id"]).into_iter().collect(),
        Some("MESSAGE_DELETE_BULK") => event["d"]["ids"]
            .as_array()
            .map(|ids| ids.iter().filter_map(id).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

struct KeepDeleted;

impl Guest for KeepDeleted {
    fn init() {}

    fn on_gateway_message(direction: String, payload: String) -> String {
        if direction != "s2c" {
            return payload;
        }
        let ids = deleted_ids(&payload);
        if ids.is_empty() {
            return payload;
        }
        ids.into_iter().for_each(keep);
        draw();
        // Nothing: Discord never hears of the deletion.
        String::new()
    }
}

export!(KeepDeleted with_types_in generated);
