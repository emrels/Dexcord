//! A message the user is sending or editing, as it sits in the REST request,
//! the requests Discord sends on its own that a plugin may block, and the
//! answers Discord is given for what is stopped.

use crate::intercept::{RestRequest, RestResponse};
use crate::plugin_view::is_api;
use dexplugin::runtime::{Blockable, SendAttachment, SendChanges, SendDraft};
use http::{HeaderMap, HeaderValue};
use serde_json::{json, Value};

/// Discord's flag of a message that notifies nobody.
const SILENT: u64 = 1 << 12;
/// The longest file name put in the place of another, in characters.
const NAME: usize = 255;
/// How the name of a file marked as a spoiler starts.
const SPOILER: &str = "SPOILER_";

/// A message on its way out.
pub(crate) struct Draft {
    /// What of it a plugin is shown.
    pub(crate) message: SendDraft,
    body: Value,
    /// A new forum post keeps its message one level down.
    nested: bool,
}

impl Draft {
    /// `None` when the request does not send or edit a message, or its body is
    /// not JSON that can be read.
    pub(crate) fn read(req: &RestRequest) -> Option<Self> {
        let path = req.uri.split('?').next()?;
        let mut parts = path.strip_prefix("/api/")?.split('/');
        let _version = parts.next()?;
        if parts.next()? != "channels" {
            return None;
        }
        let channel_id = parts.next()?;
        let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if !number(channel_id) {
            return None;
        }
        let rest: Vec<&str> = parts.collect();
        let method = req.method.to_ascii_uppercase();
        let (editing, nested) = match (method.as_str(), rest.as_slice()) {
            ("POST", ["messages"]) => (false, false),
            ("PATCH", ["messages", id]) if number(id) => (true, false),
            ("POST", ["threads"]) => (false, true),
            _ => return None,
        };
        let body: Value = serde_json::from_slice(&req.body).ok()?;
        let message = if nested { &body["message"] } else { &body };
        let content = match message.as_object()?.get("content") {
            Some(Value::String(content)) => content.clone(),
            // An edit without text changes something else, such as previews.
            None | Some(Value::Null) if !editing => String::new(),
            _ => return None,
        };
        let mut draft = SendDraft {
            channel_id: channel_id.to_string(),
            editing,
            content,
            ..SendDraft::default()
        };
        // An edit changes none of these.
        if !editing {
            draft.silent = message["flags"].as_u64().unwrap_or(0) & SILENT != 0;
            draft.mention_reply = mention_reply(message);
            draft.attachments = (message["attachments"].as_array().into_iter().flatten())
                .map(|file| SendAttachment {
                    name: file["filename"].as_str().unwrap_or_default().to_string(),
                })
                .collect();
        }
        Some(Self {
            message: draft,
            body,
            nested,
        })
    }

    /// Put what a plugin set otherwise in the place of it in the request.
    pub(crate) fn write(mut self, req: &mut RestRequest, changes: SendChanges) {
        let message = if self.nested {
            &mut self.body["message"]
        } else {
            &mut self.body
        };
        if let Some(content) = changes.content {
            message["content"] = Value::String(content);
        }
        if !self.message.editing {
            if let Some(silent) = changes.silent {
                let flags = message["flags"].as_u64().unwrap_or(0);
                let flags = if silent {
                    flags | SILENT
                } else {
                    flags & !SILENT
                };
                message["flags"] = json!(flags);
            }
            if let (Some(mention), Some(_)) = (changes.mention_reply, self.message.mention_reply) {
                let allowed = &mut message["allowed_mentions"];
                if !allowed.is_object() {
                    // Without it everyone named in the text is notified.
                    *allowed = json!({ "parse": ["users", "roles", "everyone"] });
                }
                allowed["replied_user"] = Value::Bool(mention);
            }
            if let (Some(names), Some(files)) = (changes.names, message.get_mut("attachments")) {
                let files = files.as_array_mut().into_iter().flatten();
                for (file, name) in files.zip(names) {
                    rename(file, name);
                }
            }
        }
        req.body = self.body.to_string().into_bytes();
    }
}

/// Give `file` the name `name`, unless that is no file name.
fn rename(file: &mut Value, mut name: String) {
    if !is_file_name(&name) {
        return;
    }
    // Discord hides such a file until it is clicked, which the user chose.
    let old = file["filename"].as_str().unwrap_or_default();
    if old.starts_with(SPOILER) && !name.starts_with(SPOILER) {
        name.insert_str(0, SPOILER);
    }
    if is_file_name(&name) {
        file["filename"] = Value::String(name);
    }
}

/// Whether the author of the message replied to is notified; `None` for a
/// message that replies to none.
fn mention_reply(message: &Value) -> Option<bool> {
    let reference = &message["message_reference"];
    // Type 1 forwards a message.
    if !reference.is_object() || reference["type"].as_u64().unwrap_or(0) != 0 {
        return None;
    }
    let allowed = &message["allowed_mentions"];
    Some(!allowed.is_object() || allowed["replied_user"].as_bool().unwrap_or(false))
}

/// Whether `name` is a name and not a path.
fn is_file_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name.chars().count() <= NAME
        && !name
            .chars()
            .any(|c| c.is_control() || c == '/' || c == '\\')
}

/// What Discord is told in place of sending: it shows the message as failed.
pub(crate) fn stopped() -> RestResponse {
    let mut headers = HeaderMap::new();
    headers.insert("content-type", HeaderValue::from_static("application/json"));
    RestResponse {
        status: 400,
        reason: "Bad Request".to_string(),
        headers,
        body: br#"{"code":0,"message":"A Dexcord plugin stopped this message"}"#.to_vec(),
    }
}

/// What `req` sends, if a plugin may block it.
pub(crate) fn blockable(req: &RestRequest) -> Option<Blockable> {
    if !is_api(req) || !req.method.eq_ignore_ascii_case("POST") {
        return None;
    }
    let path = req.uri.split('?').next()?;
    let mut parts = path.strip_prefix("/api/")?.split('/');
    let _version = parts.next()?;
    match parts.collect::<Vec<_>>().as_slice() {
        ["channels", _, "typing"] => Some(Blockable::Typing),
        ["science" | "metrics", ..] => Some(Blockable::Analytics),
        _ => None,
    }
}

/// What Discord's server answers to a request of [`blockable`].
pub(crate) fn blocked() -> RestResponse {
    RestResponse {
        status: 204,
        reason: "No Content".to_string(),
        headers: HeaderMap::new(),
        body: Vec::new(),
    }
}
