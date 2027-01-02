//! What messages shown otherwise really say. Discord starts an edit from what
//! it shows and saves that, so without this a plugin's change would reach the
//! server.
//!
//! Kept in memory for as long as the proxy runs, whatever becomes of the
//! plugin that made the change: Discord goes on showing it. Nothing is ever
//! dropped to make room; once full, further messages are left unchanged.

use super::merge;
use crate::intercept::RestRequest;
use crate::plugin_view;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Most changed messages remembered, and most text of theirs.
const MAX_MESSAGES: usize = 50_000;
const MAX_BYTES: usize = 32 * 1024 * 1024;
/// Most sends of this client that are told apart.
const MAX_SENDS: usize = 64;

/// What an edit could send of a message, as it is and as it was shown.
#[derive(Clone)]
struct Original {
    content: String,
    shown: String,
    /// The ids of the files that were not shown.
    hidden: Vec<String>,
    /// Files shown under another name: id, real name, shown name.
    renamed: Vec<(String, String, String)>,
}

impl Original {
    /// `None` where `shown` has nothing an edit would send otherwise.
    fn of(real: &Value, shown: &Value) -> Option<Self> {
        let text = |message: &Value| message["content"].as_str().unwrap_or_default().to_string();
        let files = |message: &Value| -> Vec<(String, String)> {
            (message["attachments"].as_array().into_iter().flatten())
                .filter_map(|file| {
                    let id = file["id"].as_str()?.to_string();
                    let name = file["filename"].as_str().unwrap_or_default();
                    Some((id, name.to_string()))
                })
                .collect()
        };
        let there = files(shown);
        let mut original = Self {
            content: text(real),
            shown: text(shown),
            hidden: Vec::new(),
            renamed: Vec::new(),
        };
        for (id, name) in files(real) {
            match there.iter().find(|(other, _)| *other == id) {
                None => original.hidden.push(id),
                Some((_, new)) if *new != name => original.renamed.push((id, name, new.clone())),
                Some(_) => {}
            }
        }
        let changed = original.content != original.shown
            || !original.hidden.is_empty()
            || !original.renamed.is_empty();
        changed.then_some(original)
    }

    fn size(&self) -> usize {
        let files = self.hidden.iter().map(String::len).sum::<usize>()
            + (self.renamed.iter())
                .map(|(id, real, shown)| id.len() + real.len() + shown.len())
                .sum::<usize>();
        self.content.len() + self.shown.len() + files
    }
}

#[derive(Default)]
struct Kept {
    messages: HashMap<String, Original>,
    bytes: usize,
    /// The marks this client gave the messages it lately sent.
    sends: VecDeque<String>,
}

#[derive(Default)]
pub(super) struct Originals(Mutex<Kept>);

impl Originals {
    pub(super) fn is_empty(&self) -> bool {
        self.lock().messages.is_empty()
    }

    /// The client is to be given `shown` for `real`. With `whole`, this is the
    /// message itself and not a quote of it, so one given as it is is
    /// forgotten. False where it cannot be remembered and so must be given as
    /// it is.
    pub(super) fn record(&self, real: &Value, shown: &Value, whole: bool) -> bool {
        let Some(id) = real["id"].as_str() else {
            return true;
        };
        let original = Original::of(real, shown);
        let mut kept = self.lock();
        if original.is_none() && !whole {
            return true;
        }
        let known = kept.messages.remove(id);
        kept.bytes -= known.as_ref().map_or(0, Original::size);
        let Some(original) = original else {
            return true;
        };
        let fits = kept.messages.len() < MAX_MESSAGES && kept.bytes + original.size() <= MAX_BYTES;
        if fits {
            kept.bytes += original.size();
            kept.messages.insert(id.to_string(), original);
        }
        fits
    }

    /// Note a message this client is sending.
    pub(super) fn sending(&self, req: &RestRequest) {
        if !plugin_view::sends_message(req) {
            return;
        }
        let Ok(body) = serde_json::from_slice::<Value>(&req.body) else {
            return;
        };
        let mark = match &body["nonce"] {
            Value::String(mark) => mark.clone(),
            Value::Number(mark) => mark.to_string(),
            _ => return,
        };
        let mut kept = self.lock();
        kept.sends.push_back(mark);
        if kept.sends.len() > MAX_SENDS {
            kept.sends.pop_front();
        }
    }

    /// Whether `message` is one this client sent, and so already shows.
    pub(super) fn sent_here(&self, message: &Value) -> bool {
        let mark = match &message["nonce"] {
            Value::String(mark) => mark.clone(),
            Value::Number(mark) => mark.to_string(),
            _ => return false,
        };
        self.lock().sends.contains(&mark)
    }

    /// Put back into an edit what the message really says, where the user left
    /// what they were shown. False for an edit of a changed message that
    /// cannot be read, which must not be saved.
    pub(super) fn restore(&self, req: &mut RestRequest) -> bool {
        let Some(id) = plugin_view::edited_message(req) else {
            return true;
        };
        let Some(original) = self.lock().messages.get(id).cloned() else {
            return true;
        };
        let Ok(mut body) = serde_json::from_slice::<Value>(&req.body) else {
            return false;
        };
        let sent = body.clone();
        if let Some(content) = body["content"].as_str() {
            let saved = merge::restored(&original.content, &original.shown, content);
            body["content"] = Value::String(saved);
        }
        // Naming the files that stay removes the others, the unseen with them.
        if let Some(files) = body.get_mut("attachments").and_then(Value::as_array_mut) {
            for file in files.iter_mut() {
                let renamed = (original.renamed.iter()).find(|(id, ..)| file["id"] == **id);
                if let Some((_, real, shown)) = renamed {
                    if file["filename"] == **shown {
                        file["filename"] = Value::String(real.clone());
                    }
                }
            }
            for id in &original.hidden {
                if !files.iter().any(|file| file["id"] == **id) {
                    files.push(json!({ "id": id }));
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
