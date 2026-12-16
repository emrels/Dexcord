//! Dexcord Gateway Test Plugin - harmless Gateway frame modification/suppression fixture.
//!
//! This plugin is intended for the manual real-client validation procedure.
//! Phoenix's server-to-client Gateway stream is compressed binary, so this
//! fixture operates on client-to-server text frames:
//! - Adds a `dexcord_test` marker field to client-to-server Heartbeat frames
//!   (`op: 1`, and Phoenix's `op: 40` QoS Heartbeat) to prove frame
//!   modification without breaking the handshake.
//! - Suppresses the client-to-server session time-spent update (`op: 41`,
//!   sent by Phoenix on connect) and `TYPING_START` dispatch events to prove
//!   frame suppression without affecting login or message delivery.
//!
//! It logs only frame metadata (direction, op/event name, byte lengths);
//! never payload content or tokens.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use core::panic::PanicInfo;

#[global_allocator]
static ALLOC: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

mod generated {
    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}

use generated::dexcord::plugin::log;
use generated::{export, Guest};

struct DexcordGatewayTest;

impl Guest for DexcordGatewayTest {
    fn init() {
        log::log(2, "dexcord-gateway-test: plugin initialized");
    }

    fn on_gateway_message(direction: String, payload: String) -> String {
        if direction != "c2s" {
            return payload;
        }

        let mut value: serde_json::Value = match serde_json::from_str(&payload) {
            Ok(value) => value,
            Err(_) => return payload,
        };

        let op = value.get("op").and_then(|op| op.as_u64());
        if matches!(op, Some(1) | Some(40)) {
            let Some(object) = value.as_object_mut() else {
                return payload;
            };
            object.insert(
                String::from("dexcord_test"),
                serde_json::Value::Bool(true),
            );
            return match serde_json::to_string(&value) {
                Ok(modified) => {
                    log::log(
                        2,
                        &format!(
                            "dexcord-gateway-test: modified c2s op={} bytes {} -> {}",
                            op.unwrap_or_default(),
                            payload.len(),
                            modified.len()
                        ),
                    );
                    modified
                }
                Err(_) => payload,
            };
        }

        if op == Some(41) {
            log::log(
                2,
                &format!(
                    "dexcord-gateway-test: suppressed c2s op=41 bytes {}",
                    payload.len()
                ),
            );
            return String::new();
        }

        if op == Some(0)
            && value.get("t").and_then(|event| event.as_str()) == Some("TYPING_START")
        {
            log::log(
                2,
                &format!(
                    "dexcord-gateway-test: suppressed c2s event=TYPING_START bytes {}",
                    payload.len()
                ),
            );
            return String::new();
        }

        payload
    }
}

export!(DexcordGatewayTest with_types_in generated);
