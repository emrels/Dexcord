//! The messages this client has been given lately, so that a plugin told of a
//! deletion or an edit can be told what was there.
//!
//! Held in memory only, never written anywhere or logged, bounded in number and
//! size, and only while a running plugin may read messages.

use crate::script::messages::message;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};

/// Most messages kept. The oldest taken in is let go first.
pub const MAX_MESSAGES: usize = 5_000;
/// Most bytes of them all together.
const MAX_BYTES: usize = 4 << 20;

/// The history, shared between whoever feeds it and the plugins told from it.
#[derive(Debug, Clone, Default)]
pub struct SharedHistory(Arc<Mutex<History>>);

#[derive(Debug, Default)]
struct History {
    wanted: bool,
    /// By message id: when it was taken in, and the message as a script is
    /// given it.
    messages: HashMap<String, (u64, String)>,
    /// The ids, by when they were taken in.
    order: BTreeMap<u64, String>,
    bytes: usize,
    next: u64,
}

impl SharedHistory {
    /// Keep messages from now on, or drop all that is kept and take no more.
    pub fn set_wanted(&self, wanted: bool) {
        let mut history = self.lock();
        history.wanted = wanted;
        if !wanted {
            *history = History::default();
        }
    }

    /// Take in what a frame of the Gateway says of messages. Call it after
    /// plugins were told of the frame: they are told what was there before it.
    pub fn apply(&self, frame: &str) {
        if !self.lock().wanted || !frame.contains("MESSAGE_") {
            return;
        }
        let Ok(frame) = serde_json::from_str::<Value>(frame) else {
            return;
        };
        let data = &frame["d"];
        let mut history = self.lock();
        match frame["t"].as_str() {
            Some("MESSAGE_CREATE" | "MESSAGE_UPDATE") => history.take(data),
            Some("MESSAGE_DELETE") => data["id"]
                .as_str()
                .into_iter()
                .for_each(|id| history.remove(id)),
            Some("MESSAGE_DELETE_BULK") => (data["ids"].as_array().into_iter().flatten())
                .filter_map(Value::as_str)
                .for_each(|id| history.remove(id)),
            _ => {}
        }
    }

    /// Take in a channel's history: the body of Discord's answer, newest first.
    pub fn take_history(&self, body: &[u8]) {
        if !self.lock().wanted {
            return;
        }
        let Ok(messages) = serde_json::from_slice::<Vec<Value>>(body) else {
            return;
        };
        let mut history = self.lock();
        messages.iter().rev().for_each(|data| history.take(data));
    }

    /// The message `id` as a script is given one, if it is known.
    pub fn get(&self, id: &str) -> Option<Value> {
        let history = self.lock();
        let (_, message) = history.messages.get(id)?;
        serde_json::from_str(message).ok()
    }

    fn lock(&self) -> MutexGuard<'_, History> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl History {
    /// Keep the message of `data`, if it says all that is told of one: a change
    /// that names no content or author says nothing of them.
    fn take(&mut self, data: &Value) {
        // Wanted can have gone while the frame was read.
        let whole = data["content"].is_string() && data["author"]["id"].is_string();
        if !self.wanted || !whole {
            return;
        }
        let Some((id, message)) = message(data) else {
            return;
        };
        self.remove(&id);
        let message = message.to_string();
        self.bytes += message.len();
        self.next += 1;
        self.order.insert(self.next, id.clone());
        self.messages.insert(id, (self.next, message));
        while self.messages.len() > MAX_MESSAGES || self.bytes > MAX_BYTES {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some((_, message)) = self.messages.remove(&oldest) {
                self.bytes -= message.len();
            }
        }
    }

    fn remove(&mut self, id: &str) {
        if let Some((taken, message)) = self.messages.remove(id) {
            self.order.remove(&taken);
            self.bytes -= message.len();
        }
    }
}
