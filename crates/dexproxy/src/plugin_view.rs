//! What plugins see of the traffic, and what they may change in it.
//!
//! Credentials stay in the proxy: headers that carry them are withheld,
//! messages that carry them are not shown at all, and a plugin cannot choose
//! where a request goes. Of REST traffic only Discord's API is shown.

use crate::intercept::{GatewayDirection, RestRequest, RestResponse};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use dexcore::{DexError, DexResult};
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use std::collections::HashMap;

/// Headers that carry credentials or send the client somewhere else.
const HIDDEN_HEADERS: [&str; 9] = [
    "authorization",
    "cookie",
    "set-cookie",
    "proxy-authorization",
    "x-fingerprint",
    "x-discord-mfa-authorization",
    "x-captcha-key",
    "location",
    "refresh",
];

/// Hosts that serve the API. Others serve updates, files and calls.
const API_HOSTS: [&str; 3] = ["discord.com", "ptb.discord.com", "canary.discord.com"];

/// Parts of a path under which URLs or bodies carry passwords or tokens, or
/// name code the client downloads.
const PRIVATE_PATHS: [&str; 10] = [
    "auth",
    "mfa",
    "oauth2",
    "connections",
    "webhooks",
    "phone-verifications",
    "distributions",
    "modules",
    "module-assets",
    "updates",
];

/// Whether `req` goes to a host that serves the API.
pub(crate) fn is_api(req: &RestRequest) -> bool {
    let host = req.host.split(':').next().unwrap_or_default();
    API_HOSTS.iter().any(|api| host.eq_ignore_ascii_case(api))
}

/// Whether this request and its answer are kept from plugins altogether.
pub(crate) fn is_private(req: &RestRequest) -> bool {
    if !is_api(req) {
        return true;
    }
    let path = req.uri.split('?').next().unwrap_or_default();
    let segments: Vec<&str> = path.split('/').collect();
    if !path.starts_with("/api/") || segments.iter().any(|part| PRIVATE_PATHS.contains(part)) {
        return true;
    }
    // Changing the own account takes the password, and can return a new token.
    let own_account = !req.method.eq_ignore_ascii_case("GET")
        && segments
            .windows(2)
            .any(|pair| pair[0] == "users" && matches!(pair[1], "@me" | "%40me"));
    own_account || has_field(&req.body, &["password", "new_password", "code"])
}

/// Whether an answer hands the client a token.
pub(crate) fn is_private_answer(req: &RestRequest, resp: &RestResponse) -> bool {
    is_private(req) || has_field(&resp.body, &["token"])
}

fn has_field(body: &[u8], fields: &[&str]) -> bool {
    serde_json::from_slice::<serde_json::Value>(body)
        .is_ok_and(|body| fields.iter().any(|field| body.get(field).is_some()))
}

/// Whether a Gateway frame carries a token: the client signing the session in
/// with Identify (op 2) or Resume (op 6), or the server handing tokens out.
pub(crate) fn carries_token(direction: GatewayDirection, text: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct Frame {
        op: u64,
        t: Option<String>,
    }
    let Ok(frame) = serde_json::from_str::<Frame>(text) else {
        return false;
    };
    match direction {
        GatewayDirection::ClientToServer => matches!(frame.op, 2 | 6),
        GatewayDirection::ServerToClient => matches!(
            frame.t.as_deref(),
            Some("READY" | "VOICE_SERVER_UPDATE" | "STREAM_SERVER_UPDATE")
        ),
    }
}

/// Whether a message from the server is about a chat message. Only these are
/// shown of the compressed stream: the rest carries sessions, account details
/// and much else no feature needs yet.
pub(crate) fn is_message_event(text: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct Frame {
        t: Option<String>,
    }
    serde_json::from_str::<Frame>(text).is_ok_and(|frame| {
        matches!(
            frame.t.as_deref(),
            Some("MESSAGE_CREATE" | "MESSAGE_UPDATE" | "MESSAGE_DELETE" | "MESSAGE_DELETE_BULK")
        )
    })
}

/// Whether a changed message is still the same one to the client: it counts
/// dispatches by `s` and reads them by `op` and `t`.
pub(crate) fn same_dispatch(original: &str, changed: &str) -> bool {
    let head = |text: &str| {
        let value = serde_json::from_str::<serde_json::Value>(text).ok()?;
        Some(["op", "t", "s"].map(|key| value.get(key).cloned()))
    };
    head(changed).is_some_and(|changed| Some(changed) == head(original))
}

/// The JSON a plugin is given for a request.
pub(crate) fn request_json(req: &RestRequest) -> String {
    serde_json::json!({
        "method": req.method,
        "uri": req.uri,
        "host": req.host,
        "headers": visible(&req.headers),
        "body": STANDARD.encode(&req.body),
    })
    .to_string()
}

/// Take a plugin's answer over into `req`. Only headers and body are its to
/// change.
pub(crate) fn apply_request(req: &mut RestRequest, answer: &str) -> DexResult<()> {
    #[derive(serde::Deserialize)]
    struct Answer {
        headers: HashMap<String, String>,
        body: String,
    }
    let answer: Answer = serde_json::from_str(answer)?;
    req.body = decode(&answer.body)?;
    req.headers = merged(answer.headers, &req.headers);
    Ok(())
}

/// The JSON a plugin is given for a response.
pub(crate) fn response_json(resp: &RestResponse) -> String {
    serde_json::json!({
        "status": resp.status,
        "reason": resp.reason,
        "headers": visible(&resp.headers),
        "body": STANDARD.encode(&resp.body),
    })
    .to_string()
}

/// Take a plugin's answer over into `resp`. The status may not become a
/// redirect, and the reason phrase is never the plugin's.
pub(crate) fn apply_response(resp: &mut RestResponse, answer: &str) -> DexResult<()> {
    #[derive(serde::Deserialize)]
    struct Answer {
        status: u16,
        headers: HashMap<String, String>,
        body: String,
    }
    let answer: Answer = serde_json::from_str(answer)?;
    let body = decode(&answer.body)?;
    if answer.status != resp.status {
        let status = StatusCode::from_u16(answer.status)
            .ok()
            .filter(|s| s.is_success() || s.is_client_error() || s.is_server_error())
            .ok_or_else(|| DexError::plugin(format!("Status {} refused", answer.status)))?;
        resp.status = answer.status;
        resp.reason = status.canonical_reason().unwrap_or("Unknown").to_string();
    }
    resp.body = body;
    resp.headers = merged(answer.headers, &resp.headers);
    Ok(())
}

fn hidden(name: &HeaderName) -> bool {
    HIDDEN_HEADERS.contains(&name.as_str())
}

fn visible(headers: &HeaderMap) -> HashMap<String, String> {
    headers
        .iter()
        .filter(|(name, _)| !hidden(name))
        .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_string())))
        .collect()
}

/// The plugin's headers, with the hidden ones as they were in `original`.
fn merged(answered: HashMap<String, String>, original: &HeaderMap) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in answered {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(&value),
        ) {
            if !hidden(&name) {
                headers.append(name, value);
            }
        }
    }
    for (name, value) in original {
        if hidden(name) {
            headers.append(name.clone(), value.clone());
        }
    }
    headers
}

fn decode(body: &str) -> DexResult<Vec<u8>> {
    STANDARD
        .decode(body)
        .map_err(|e| DexError::plugin(format!("Base64 decode error: {e}")))
}
