//! What messages shown otherwise really say. Discord starts an edit from what
//! it shows and saves that, so without this a plugin's change would reach the
//! server.
//!
//! An edit box may have been opened on an earlier showing than the latest, so
//! each changed message keeps its last few. Kept in memory for as long as the
//! proxy runs, whatever becomes of the plugin that made the change. Nothing is
//! dropped to make room; once full, further messages are left unchanged.
//!
//! The text is gone with the proxy, but the client's copy may not be: which
//! messages were changed is noted on disk (see [`marked`](super::marked)), and
//! one of them is not saved until the client has been given it again.

use super::marked::Marked;
use super::merge;
use crate::intercept::RestRequest;
use crate::plugin_view;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Most changed messages remembered, and most text of theirs.
const MAX_MESSAGES: usize = 50_000;
const MAX_BYTES: usize = 32 * 1024 * 1024;
/// Most showings of one message remembered.
const MAX_VERSIONS: usize = 4;
/// Most sends of this client that are told apart.
const MAX_SENDS: usize = 64;

/// What an edit could send of a file.
#[derive(Clone, PartialEq)]
struct File {
    id: String,
    name: String,
    flags: u64,
}

fn files(message: &Value) -> Vec<File> {
    (message["attachments"].as_array().into_iter().flatten())
        .filter_map(|file| {
            Some(File {
                id: file["id"].as_str()?.to_string(),
                name: file["filename"].as_str().unwrap_or_default().to_string(),
                flags: file["flags"].as_u64().unwrap_or_default(),
            })
        })
        .collect()
}

/// One showing of a message: what an edit could send, as it was and as shown.
#[derive(Clone, PartialEq)]
struct Version {
    content: String,
    shown: String,
    /// The files not shown, each with its place among them all.
    hidden: Vec<(usize, String)>,
    /// Files shown otherwise: as they are, and as shown.
    altered: Vec<(File, File)>,
}

impl Version {
    fn of(real: &Value, shown: &Value) -> Self {
        let text = |message: &Value| message["content"].as_str().unwrap_or_default().to_string();
        let there = files(shown);
        let mut version = Self {
            content: text(real),
            shown: text(shown),
            hidden: Vec::new(),
            altered: Vec::new(),
        };
        for (place, file) in files(real).into_iter().enumerate() {
            match there.iter().find(|other| other.id == file.id) {
                None => version.hidden.push((place, file.id)),
                Some(other) if *other != file => version.altered.push((file, other.clone())),
                Some(_) => {}
            }
        }
        version
    }

    /// Whether an edit would send anything otherwise than it is.
    fn changed(&self) -> bool {
        self.content != self.shown || !self.hidden.is_empty() || !self.altered.is_empty()
    }

    fn size(&self) -> usize {
        let hidden: usize = self.hidden.iter().map(|(_, id)| id.len()).sum();
        let altered: usize = (self.altered.iter())
            .map(|(real, shown)| real.id.len() + real.name.len() + shown.name.len())
            .sum();
        self.content.len() + self.shown.len() + hidden + altered
    }
}

#[derive(Default)]
struct Kept {
    /// The showings of each changed message, the latest last.
    messages: HashMap<String, Vec<Version>>,
    bytes: usize,
    /// The marks this client gave the messages it lately sent.
    sends: VecDeque<String>,
    /// The messages the client may hold as changed.
    marked: Marked,
}

#[derive(Default)]
pub(super) struct Originals(Mutex<Kept>);

impl Originals {
    /// Note in `file` which messages were changed, for the next run.
    pub(super) fn noting_in(file: PathBuf) -> Self {
        Self(Mutex::new(Kept {
            marked: Marked::kept_in(file),
            ..Kept::default()
        }))
    }

    /// Whether no message has been changed since this began.
    pub(super) fn is_empty(&self) -> bool {
        self.lock().messages.is_empty()
    }

    /// Whether the client may hold a changed message from before.
    pub(super) fn any_marked(&self) -> bool {
        !self.lock().marked.is_empty()
    }

    /// Write down what has changed of the note on disk.
    pub(super) fn save(&self) {
        self.lock().marked.save();
    }

    /// The client is to be given `shown` for `real`. With `whole`, this is the
    /// message itself and not a quote of it, and so the latest showing. False
    /// where a change cannot be remembered and so must not be made.
    pub(super) fn record(&self, real: &Value, shown: &Value, whole: bool) -> bool {
        let Some(id) = real["id"].as_str() else {
            return true;
        };
        let version = Version::of(real, shown);
        let changed = version.changed();
        let mut kept = self.lock();
        // Whatever becomes of this, the client is no longer left with only
        // what an earlier run showed it.
        if whole {
            kept.marked.seen(id);
        }
        let known = kept.messages.get(id);
        if known.is_none() && !changed {
            // Given whole and as it is, the client holds no change of it.
            if whole {
                kept.marked.remove(id);
            }
            return true;
        }
        let mut versions = known.cloned().unwrap_or_default();
        let before: usize = versions.iter().map(Version::size).sum();
        let seen = versions.iter().position(|other| *other == version);
        match seen {
            Some(at) if whole => {
                versions.remove(at);
                versions.push(version);
            }
            Some(_) => {}
            None if whole => versions.push(version),
            // A quote says nothing of what the message itself is now shown as.
            None => versions.insert(versions.len().saturating_sub(1), version),
        }
        if versions.len() > MAX_VERSIONS {
            versions.remove(0);
        }
        let bytes = kept.bytes - before + versions.iter().map(Version::size).sum::<usize>();
        let full = !kept.messages.contains_key(id) && kept.messages.len() >= MAX_MESSAGES;
        if full || bytes > MAX_BYTES || (changed && !kept.marked.add(id)) {
            return !changed;
        }
        kept.bytes = bytes;
        kept.messages.insert(id.to_string(), versions);
        true
    }

    /// Note a message this client is sending.
    pub(super) fn sending(&self, req: &RestRequest) {
        if !plugin_view::sends_message(req) {
            return;
        }
        let Ok(body) = serde_json::from_slice::<Value>(&req.body) else {
            return;
        };
        let Some(mark) = mark(&body) else {
            return;
        };
        let mut kept = self.lock();
        kept.sends.push_back(mark);
        if kept.sends.len() > MAX_SENDS {
            kept.sends.pop_front();
        }
    }

    /// Whether `message` is one this client sent, and so already shows.
    pub(super) fn sent_here(&self, message: &Value) -> bool {
        mark(message).is_some_and(|mark| self.lock().sends.contains(&mark))
    }

    /// Put back into an edit what the message really says, where the user left
    /// what they were shown. False for an edit of a changed message that
    /// cannot be read, or whose original is not known: it must not be saved.
    pub(super) fn restore(&self, req: &mut RestRequest) -> bool {
        let Some(id) = plugin_view::edited_message(req) else {
            return true;
        };
        let (versions, unseen) = {
            let kept = self.lock();
            (kept.messages.get(id).cloned(), kept.marked.unseen(id))
        };
        // The client may still show it as an earlier run changed it, which
        // what is remembered now, from a quote of it, says nothing of.
        if unseen {
            return serde_json::from_slice::<Value>(&req.body).is_ok_and(|body| {
                body.get("content").is_none() && body.get("attachments").is_none()
            });
        }
        let Some(versions) = versions else {
            return true;
        };
        let Ok(mut body) = serde_json::from_slice::<Value>(&req.body) else {
            return false;
        };
        let sent = body.clone();
        if let Some(content) = body["content"].as_str() {
            body["content"] = Value::String(saved(&versions, content));
        }
        // Naming the files that stay removes the others, the unseen with them.
        // It is of the files as the client has them now.
        let latest = versions.last();
        let named = body.get_mut("attachments").and_then(Value::as_array_mut);
        if let (Some(latest), Some(named)) = (latest, named) {
            for file in named.iter_mut() {
                let altered = (latest.altered.iter()).find(|(real, _)| file["id"] == *real.id);
                if let Some((real, shown)) = altered {
                    put_back(file, real, shown);
                }
            }
            for (place, id) in &latest.hidden {
                if !named.iter().any(|file| file["id"] == **id) {
                    named.insert((*place).min(named.len()), json!({ "id": id }));
                }
            }
        }
        if body != sent {
            req.body = body.to_string().into_bytes();
        }
        true
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The mark a client gives a message it sends, to know it again.
fn mark(message: &Value) -> Option<String> {
    match &message["nonce"] {
        Value::String(mark) => Some(mark.clone()),
        Value::Number(mark) => Some(mark.to_string()),
        _ => None,
    }
}

/// What is to be saved of the text `sent`, by the showing it was made from:
/// the one it is, else the one it is nearest to.
fn saved(versions: &[Version], sent: &str) -> String {
    let latest_first = || versions.iter().rev();
    let untouched = latest_first().find(|version| version.shown.trim() == sent);
    if let Some(version) = untouched {
        return version.content.clone();
    }
    if latest_first().any(|version| version.content == sent) {
        return sent.to_string();
    }
    latest_first()
        .min_by_key(|version| merge::distance(&version.shown, sent))
        .map_or_else(
            || sent.to_string(),
            |version| merge::restored(&version.content, &version.shown, sent),
        )
}

/// Give a file the client names what it really is, where it says what was shown.
fn put_back(file: &mut Value, real: &File, shown: &File) {
    if file["filename"] == *shown.name {
        file["filename"] = Value::String(real.name.clone());
    }
    if file["flags"].as_u64() == Some(shown.flags) {
        file["flags"] = real.flags.into();
    }
    if file.get("is_spoiler").is_some() {
        file["is_spoiler"] = (real.flags & (1 << 3) != 0).into();
    }
}
