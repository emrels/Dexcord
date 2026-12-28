//! A message the user is sending or editing, as it sits in the REST request,
//! and the answer Discord is given when a plugin stops it.

use crate::intercept::{RestRequest, RestResponse};
use http::{HeaderMap, HeaderValue};
use serde_json::Value;

/// The text of a message on its way out.
pub(crate) struct Draft {
    pub(crate) channel_id: String,
    pub(crate) editing: bool,
    /// Empty for a message of attachments or a sticker alone.
    pub(crate) content: String,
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
        Some(Self {
            channel_id: channel_id.to_string(),
            editing,
            content,
            body,
            nested,
        })
    }

    /// Put `content` in the place of the text of the request.
    pub(crate) fn write(mut self, req: &mut RestRequest, content: String) {
        let message = if self.nested {
            &mut self.body["message"]
        } else {
            &mut self.body
        };
        message["content"] = Value::String(content);
        req.body = self.body.to_string().into_bytes();
    }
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
