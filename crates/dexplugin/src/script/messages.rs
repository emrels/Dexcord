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

/// A Gateway frame that tells of messages.
pub(crate) struct MessageEvent {
    frame: Value,
    /// The API event it is.
    pub(crate) name: &'static str,
}

impl MessageEvent {
    pub(crate) fn parse(payload: &str) -> Option<Self> {
        // Most frames are about something else; do not parse those.
        if !payload.contains("MESSAGE_") {
            return None;
        }
        let frame: Value = serde_json::from_str(payload).ok()?;
        let name = match frame["t"].as_str()? {
            "MESSAGE_CREATE" => "messageCreate",
            // Added previews and pins come the same way, without an edit time.
            "MESSAGE_UPDATE" if frame["d"]["edited_timestamp"].is_string() => "messageUpdate",
            "MESSAGE_DELETE" | "MESSAGE_DELETE_BULK" => "messageDelete",
            _ => return None,
        };
        Some(Self { frame, name })
    }

    /// What handlers are given: once for each message the frame is about, with
    /// the message's id.
    pub(crate) fn data(&self) -> Vec<(String, Value)> {
        let data = &self.frame["d"];
        let place = |id: &str| {
            let mut fields = json!({ "id": id, "channelId": data["channel_id"] });
            if let Some(guild) = data["guild_id"].as_str() {
                fields["guildId"] = json!(guild);
            }
            fields
        };
        if self.name == "messageDelete" {
            let one = data["id"].as_str();
            let many = data["ids"].as_array().into_iter().flatten();
            return one
                .into_iter()
                .chain(many.filter_map(Value::as_str))
                .map(|id| (id.to_string(), place(id)))
                .collect();
        }
        let Some(id) = data["id"].as_str() else {
            return Vec::new();
        };
        let author = &data["author"];
        let mut message = place(id);
        message["author"] = json!({
            "id": author["id"],
            "name": author["global_name"].as_str().or(author["username"].as_str()),
        });
        message["content"] = json!(data["content"].as_str().unwrap_or_default());
        let sent = id.parse::<u64>().map_or(0, |id| (id >> 22) + DISCORD_EPOCH);
        message["sentAt"] = json!(sent);
        let fields = match self.name {
            "messageUpdate" => json!({ "message": message }),
            _ => message,
        };
        vec![(id.to_string(), fields)]
    }

    /// The frame without the deletions of the messages in `kept`: `None` when
    /// it has nothing left to say.
    pub(crate) fn without(mut self, kept: &[String]) -> Option<String> {
        let ids = self.frame["d"]["ids"].as_array_mut()?;
        ids.retain(|id| !id.as_str().is_some_and(|id| kept.iter().any(|k| k == id)));
        (!ids.is_empty()).then(|| self.frame.to_string())
    }
}
