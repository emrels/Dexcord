//! What a script is shown of a message before Discord is, and what it answers.

use serde::Deserialize;
use serde_json::Value;

/// Longest text a script may have a message say; Discord's own limit is lower.
const MAX_CONTENT: usize = 16 * 1024;
/// Longest answer that is read, for all the messages of one call.
const MAX_ANSWER: usize = 1024 * 1024;

/// What a script set otherwise in one message it was shown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewChanges {
    pub content: Option<String>,
    /// The message is not to be shown.
    #[serde(default)]
    pub hide: bool,
    /// Its previews of links and other embeds are not to be shown.
    #[serde(default)]
    pub hide_embeds: bool,
    /// One for each attachment, in their order.
    pub attachments: Option<Vec<Option<AttachmentChange>>>,
}

/// What a script set otherwise in one attachment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct AttachmentChange {
    #[serde(default)]
    pub hidden: bool,
    pub spoiler: Option<bool>,
}

/// What a script is shown of a message: `message` as an event names it, and the
/// files that come with it. `data` is the message as Discord sends it.
pub(crate) fn shown(data: &Value) -> Option<Value> {
    let (_, mut message) = super::messages::message(data)?;
    let attachments = data["attachments"].as_array().into_iter().flatten();
    message["attachments"] = attachments
        .map(|attachment| {
            let name = attachment["filename"].as_str().unwrap_or_default();
            let flagged = attachment["flags"].as_u64().unwrap_or_default() & SPOILER != 0;
            serde_json::json!({
                "name": name,
                "spoiler": flagged || name.starts_with(SPOILER_NAME),
            })
        })
        .collect();
    Some(message)
}

/// Read a script's answer to `messageView`: one entry for each of `count`
/// messages, `None` where it changed nothing. `None` for all if unreadable.
pub(crate) fn changes(answer: &str, count: usize) -> Option<Vec<Option<ViewChanges>>> {
    if answer.len() > MAX_ANSWER {
        return None;
    }
    let changes: Vec<Option<ViewChanges>> = serde_json::from_str(answer).ok()?;
    (changes.len() == count).then_some(changes)
}

/// The flag of an attachment that is shown only when clicked.
const SPOILER: u64 = 1 << 3;
/// How the name of such a file begins.
const SPOILER_NAME: &str = "SPOILER_";
/// What is left of a message that is to be hidden and cannot be taken out.
const HIDDEN: &str = "*Hidden by a plugin*";

impl ViewChanges {
    /// Make `data`, a message as Discord sends it, say what was changed.
    /// Hiding is the caller's: see [`Self::blank`].
    pub fn apply(&self, data: &mut Value) {
        if let Some(content) = &self.content {
            if content.len() <= MAX_CONTENT {
                data["content"] = Value::String(content.clone());
            }
        }
        if self.hide_embeds && data["embeds"].is_array() {
            data["embeds"] = Value::Array(Vec::new());
        }
        let (Some(changes), Some(attachments)) =
            (&self.attachments, data["attachments"].as_array_mut())
        else {
            return;
        };
        let mut changes = changes.iter();
        attachments.retain_mut(|attachment| {
            let Some(Some(change)) = changes.next() else {
                return true;
            };
            if let Some(spoiler) = change.spoiler {
                set_spoiler(attachment, spoiler);
            }
            !change.hidden
        });
    }

    /// Leave nothing of what `data` says, for a message that has to stay.
    pub fn blank(data: &mut Value) {
        let Some(message) = data.as_object_mut() else {
            return;
        };
        message.insert("content".into(), HIDDEN.into());
        for list in ["attachments", "embeds", "sticker_items", "components"] {
            if message.contains_key(list) {
                message.insert(list.into(), Value::Array(Vec::new()));
            }
        }
        message.remove("poll");
        message.remove("message_snapshots");
    }
}

fn set_spoiler(attachment: &mut Value, spoiler: bool) {
    let flags = attachment["flags"].as_u64().unwrap_or_default();
    let name = attachment["filename"].as_str().unwrap_or_default();
    let bare = name.strip_prefix(SPOILER_NAME).unwrap_or(name);
    let name = if spoiler {
        format!("{SPOILER_NAME}{bare}")
    } else {
        bare.to_string()
    };
    attachment["filename"] = name.into();
    attachment["flags"] = if spoiler {
        flags | SPOILER
    } else {
        flags & !SPOILER
    }
    .into();
}
