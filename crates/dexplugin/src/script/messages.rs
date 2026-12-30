//! What a script is told of messages, and what its answers about them come to.

use super::MAX_MESSAGE;
use serde::Deserialize;
use serde_json::{json, Value};

/// Milliseconds since 1970 at which Discord's ids start counting.
const DISCORD_EPOCH: u64 = 1_420_070_400_000;

/// What a plugin made of a message the user is sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendVerdict {
    Unchanged,
    Changed(String),
    Cancelled,
}

/// Read a script's answer to `messageSend`; `None` for one that cannot be read.
pub(crate) fn verdict(answer: &str) -> Option<SendVerdict> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        cancel: bool,
        content: Option<String>,
    }
    if answer.len() > MAX_MESSAGE {
        return None;
    }
    Some(match serde_json::from_str::<Answer>(answer).ok()? {
        Answer { cancel: true, .. } => SendVerdict::Cancelled,
        Answer {
            content: Some(content),
            ..
        } => SendVerdict::Changed(content),
        _ => SendVerdict::Unchanged,
    })
}

/// Whether a script's answer to a deletion keeps the message.
pub(crate) fn keeps(answer: &str) -> bool {
    flags(answer).keep
}

/// Whether the engine refused a `keep()` for want of its permission.
pub(crate) fn refused_keep(answer: &str) -> bool {
    flags(answer).refused
}

#[derive(Default, Deserialize)]
struct Flags {
    keep: bool,
    #[serde(default)]
    refused: bool,
}

/// What the engine says of an event, nothing of it if it cannot be read.
fn flags(answer: &str) -> Flags {
    (answer.len() <= MAX_MESSAGE)
        .then(|| serde_json::from_str(answer).ok())
        .flatten()
        .unwrap_or_default()
}

// What handlers are given of the frames about messages, from the frame's `d`.

pub(crate) fn created(data: &Value) -> Vec<(String, Value)> {
    message(data).into_iter().collect()
}

pub(crate) fn updated(data: &Value) -> Vec<(String, Value)> {
    // Added previews and pins come the same way, without an edit time.
    if !data["edited_timestamp"].is_string() {
        return Vec::new();
    }
    message(data)
        .map(|(id, message)| (id, json!({ "message": message })))
        .into_iter()
        .collect()
}

pub(crate) fn deleted(data: &Value) -> Vec<(String, Value)> {
    let one = data["id"].as_str();
    let many = data["ids"].as_array().into_iter().flatten();
    one.into_iter()
        .chain(many.filter_map(Value::as_str))
        .map(|id| (id.to_string(), place(data, id)))
        .collect()
}

/// Where the message `id` of a frame is.
fn place(data: &Value, id: &str) -> Value {
    let mut fields = json!({ "id": id, "channelId": data["channel_id"] });
    if let Some(guild) = data["guild_id"].as_str() {
        fields["guildId"] = json!(guild);
    }
    fields
}

fn message(data: &Value) -> Option<(String, Value)> {
    let id = data["id"].as_str()?;
    let author = &data["author"];
    let mut message = place(data, id);
    message["author"] = json!({
        "id": author["id"],
        "name": author["global_name"].as_str().or(author["username"].as_str()),
    });
    message["content"] = json!(data["content"].as_str().unwrap_or_default());
    let sent = id.parse::<u64>().map_or(0, |id| (id >> 22) + DISCORD_EPOCH);
    message["sentAt"] = json!(sent);
    Some((id.to_string(), message))
}
