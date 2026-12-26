//! An example of a plugin with a window of its own: a button in the corner
//! opens a panel that counts Gateway frames.
//!
//! It only counts: frame contents are passed through unread.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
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

static OPEN: AtomicBool = AtomicBool::new(false);
static SENT: AtomicU32 = AtomicU32::new(0);
static RECEIVED: AtomicU32 = AtomicU32::new(0);

/// The button that is always there, and the window while it is open.
fn draw() {
    let mut panels = alloc::vec![json!({
        "id": "launcher", "anchor": "bottom-right", "x": 24, "y": 96,
        "width": 96, "height": 32, "color": "#00000000",
        "items": [{
            "type": "button", "id": "toggle", "x": 0, "y": 0, "width": 96, "height": 32,
            "label": "Panel", "color": "#5865f2", "radius": 16,
        }],
    })];
    if OPEN.load(Relaxed) {
        panels.push(json!({
            "id": "window", "anchor": "bottom-right", "x": 24, "y": 140,
            "width": 280, "height": 150, "radius": 16,
            "items": [
                { "type": "text", "x": 20, "y": 14, "size": 18, "text": "Gateway frames" },
                { "type": "text", "x": 20, "y": 50,
                  "text": format!("Sent: {}", SENT.load(Relaxed)) },
                { "type": "text", "x": 20, "y": 74,
                  "text": format!("Received: {}", RECEIVED.load(Relaxed)) },
                { "type": "button", "id": "reset", "x": 20, "y": 106, "width": 110,
                  "height": 30, "label": "Reset", "radius": 10 },
                { "type": "button", "id": "toggle", "x": 150, "y": 106, "width": 110,
                  "height": 30, "label": "Close", "radius": 10 },
            ],
        }));
    }
    ui::set_scene(&json!({ "panels": panels }).to_string());
}

struct Panel;

impl Guest for Panel {
    fn init() {
        draw();
    }

    fn on_gateway_message(direction: String, payload: String) -> String {
        let counter = if direction == "c2s" { &SENT } else { &RECEIVED };
        counter.fetch_add(1, Relaxed);
        if OPEN.load(Relaxed) {
            draw();
        }
        payload
    }

    fn on_ui_event(event_json: String) {
        let event: Value = serde_json::from_str(&event_json).unwrap_or_default();
        match event["button"].as_str() {
            Some("toggle") => {
                OPEN.fetch_xor(true, Relaxed);
            }
            Some("reset") => {
                SENT.store(0, Relaxed);
                RECEIVED.store(0, Relaxed);
            }
            _ => return,
        }
        draw();
    }
}

export!(Panel with_types_in generated);
