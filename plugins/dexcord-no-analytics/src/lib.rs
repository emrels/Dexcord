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

/// The setting that controls an analytics endpoint and the list it uploads, or
/// `None` for any other path.
fn endpoint(uri: &str) -> Option<&'static str> {
    let path = uri.split('?').next()?;
    let mut segments = path.strip_prefix("/api/")?.split('/').skip(1);
    match segments.next()? {
        "science" => Some("science"),
        "metrics" => Some("metrics"),
        _ => None,
    }
}

/// The upload to send instead of `body`: an empty list, and the upload's own
/// `token` if it had one, without which Discord refuses the request.
fn emptied(setting: &str, body: Option<&str>) -> String {
    let list = if setting == "science" {
        "events"
    } else {
        "metrics"
    };
    let mut upload = serde_json::Map::new();
    upload.insert(
        list.to_string(),
        serde_json::Value::Array(Default::default()),
    );
    let token = body
        .and_then(|body| STANDARD.decode(body).ok())
        .and_then(|body| serde_json::from_slice::<serde_json::Value>(&body).ok())
        .and_then(|mut body| body.get_mut("token").map(serde_json::Value::take))
        .filter(serde_json::Value::is_string);
    if let Some(token) = token {
        upload.insert("token".to_string(), token);
    }
    serde_json::Value::Object(upload).to_string()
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
            .and_then(endpoint)
            // Blocking is on unless it was switched off.
            .filter(|setting| settings::get(setting) != "false")
            .map(|setting| {
                let body = request.get("body").and_then(|body| body.as_str());
                emptied(setting, body)
            });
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
