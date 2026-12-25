//! Empties the bodies of Discord's analytics uploads before they leave the
//! machine. The request is still sent, so the client sees an ordinary reply.
//!
//! It never logs request contents.

#![no_std]

extern crate alloc;

use alloc::string::{String, ToString};
use base64::{engine::general_purpose::STANDARD, Engine};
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

use generated::dexcord::plugin::{log, settings};
use generated::{export, Guest};

struct NoAnalytics;

/// The setting that controls an analytics endpoint and its empty upload, or
/// `None` for any other path.
fn empty_body(uri: &str) -> Option<(&'static str, &'static str)> {
    let path = uri.split('?').next()?;
    let mut segments = path.strip_prefix("/api/")?.split('/').skip(1);
    match segments.next()? {
        "science" => Some(("science", r#"{"events":[]}"#)),
        "metrics" => Some(("metrics", r#"{"metrics":[]}"#)),
        _ => None,
    }
}

impl Guest for NoAnalytics {
    fn init() {
        log::log(2, "dexcord-no-analytics: plugin initialized");
    }

    fn on_rest_request(request_json: String) -> String {
        let Ok(mut request) = serde_json::from_str::<serde_json::Value>(&request_json) else {
            return String::new();
        };
        let replacement = request
            .get("uri")
            .and_then(|uri| uri.as_str())
            .and_then(empty_body)
            // Blocking is on unless it was switched off.
            .filter(|(setting, _)| settings::get(setting) != "false")
            .map(|(_, body)| body);
        let (Some(body), Some(fields)) = (replacement, request.as_object_mut()) else {
            // An empty result leaves the request unchanged.
            return String::new();
        };

        fields.insert("body".to_string(), STANDARD.encode(body).into());
        if let Some(headers) = fields.get_mut("headers").and_then(|h| h.as_object_mut()) {
            // The replacement is plain JSON, whatever the original encoding was.
            headers.remove("content-encoding");
        }
        log::log(1, "dexcord-no-analytics: emptied an analytics upload");
        serde_json::to_string(&request).unwrap_or_default()
    }
}

export!(NoAnalytics with_types_in generated);
