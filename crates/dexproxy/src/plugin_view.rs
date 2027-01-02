//! What of the traffic plugins are told of.
//!
//! Credentials stay in the proxy: messages that carry them are not shown at
//! all. A script is never given a request, and of REST traffic only a message
//! on its way to Discord's API concerns it.

use crate::intercept::{GatewayDirection, RestRequest};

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

/// Whether `req` asks for the messages of one channel.
pub(crate) fn is_history(req: &RestRequest) -> bool {
    let path = req.uri.split('?').next().unwrap_or_default();
    let segments: Vec<&str> = path.split('/').collect();
    req.method.eq_ignore_ascii_case("GET")
        && is_api(req)
        && matches!(
            segments[..],
            ["", "api", _, "channels", channel, "messages"]
                if channel.bytes().all(|byte| byte.is_ascii_digit())
        )
}

/// Whether `req` sends a new message.
pub(crate) fn sends_message(req: &RestRequest) -> bool {
    let path = req.uri.split('?').next().unwrap_or_default();
    let segments: Vec<&str> = path.split('/').collect();
    req.method.eq_ignore_ascii_case("POST")
        && is_api(req)
        && matches!(segments[..], ["", "api", _, "channels", _, "messages"])
}

/// The id of the message `req` edits, if it edits one.
pub(crate) fn edited_message(req: &RestRequest) -> Option<&str> {
    let path = req.uri.split('?').next().unwrap_or_default();
    let segments: Vec<&str> = path.split('/').collect();
    if !req.method.eq_ignore_ascii_case("PATCH") || !is_api(req) {
        return None;
    }
    match segments[..] {
        ["", "api", _, "channels", _, "messages", id] => Some(id),
        _ => None,
    }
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
