//! Replaces text in a message while it is being sent or edited, by rules the
//! user wrote. It acts only on the user's own request and sends nothing itself.
//!
//! It never logs message contents.

#![no_std]

extern crate alloc;

use alloc::string::{String, ToString};
use base64::{engine::general_purpose::STANDARD, Engine};
use core::panic::PanicInfo;
use serde_json::Value;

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

/// Longest message Discord accepts from any account.
const MAX_MESSAGE: usize = 4000;

struct MessageEditor;

/// Whether this request sends a message or edits one.
fn writes_message(method: &str, uri: &str) -> bool {
    let path = uri.split('?').next().unwrap_or_default();
    let Some(rest) = path.strip_prefix("/api/") else {
        return false;
    };
    let mut segments = rest.split('/').skip(1);
    let (channels, _channel, messages) = (segments.next(), segments.next(), segments.next());
    if channels != Some("channels") || messages != Some("messages") {
        return false;
    }
    let message = segments.next();
    segments.next().is_none()
        && matches!((method, message), ("POST", None) | ("PATCH", Some(_)))
}

/// Apply every `from => to` line of `rules` to `text`, in order.
fn replace(rules: &str, text: &str) -> String {
    let mut out = text.to_string();
    for rule in rules.lines() {
        if let Some((from, to)) = rule.split_once("=>") {
            let (from, to) = (from.trim(), to.trim());
            if !from.is_empty() {
                out = out.replace(from, to);
            }
        }
        // A rule that multiplies text must not run away.
        if out.len() > MAX_MESSAGE * 4 {
            return text.to_string();
        }
    }
    out
}

/// The request with its message rewritten, or `None` to leave it alone.
fn edited(request_json: &str, rules: &str) -> Option<String> {
    let mut request: Value = serde_json::from_str(request_json).ok()?;
    let method = request.get("method")?.as_str()?;
    if !writes_message(method, request.get("uri")?.as_str()?) {
        return None;
    }
    // A compressed or multipart body does not parse and is left alone.
    let body = STANDARD.decode(request.get("body")?.as_str()?).ok()?;
    let mut message: Value = serde_json::from_slice(&body).ok()?;
    let content = message.get("content")?.as_str()?;
    let replaced = replace(rules, content);
    if replaced == content || replaced.chars().count() > MAX_MESSAGE {
        return None;
    }
    message["content"] = replaced.into();
    request["body"] = STANDARD
        .encode(serde_json::to_string(&message).ok()?)
        .into();
    serde_json::to_string(&request).ok()
}

impl Guest for MessageEditor {
    fn init() {
        log::log(2, "dexcord-message-editor: plugin initialized");
    }

    fn on_rest_request(request_json: String) -> String {
        // An empty result leaves the request unchanged.
        edited(&request_json, &settings::get("rules")).unwrap_or_default()
    }
}

export!(MessageEditor with_types_in generated);
