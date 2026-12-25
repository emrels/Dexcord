//! Dexcord Logger Plugin - Logs gateway events to console.
//!
//! This plugin demonstrates the basic structure of a Dexcord plugin using
//! the WASM Component Model. It receives gateway events and logs them.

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

// Include the generated bindings from build.rs
mod generated {
    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}

// Use the generated bindings
use generated::dexcord::plugin::{log, settings};
use generated::{export, Guest};

/// Plugin state (minimal for this example)
struct DexcordLogger;

impl Guest for DexcordLogger {
    /// Initialize the plugin
    fn init() {
        // Plugin initialization - log that we're loaded
        log::log(2, "dexcord-logger: plugin initialized");
    }

    /// Handle gateway messages
    ///
    /// `direction` is "c2s" (client to server) or "s2c" (server to client)
    /// `payload` is the message content (text or base64-encoded binary)
    /// Returns the modified payload, or empty string to suppress
    fn on_gateway_message(direction: String, payload: String) -> String {
        // Log only frame metadata; never log payload content or tokens.
        let wanted = settings::get("direction");
        if matches!(wanted.as_str(), "" | "both") || wanted == direction {
            let log_msg = format!(
                "dexcord-logger: gateway [{}] {} bytes",
                direction,
                payload.len()
            );
            log::log(2, &log_msg);
        }

        // Return unmodified payload (pass through)
        payload
    }
}

// Export the plugin entry points
export!(DexcordLogger with_types_in generated);
