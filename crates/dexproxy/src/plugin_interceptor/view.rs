//! How the messages given to the client are to look, as plugins have it.
//!
//! The user's own messages are left as they are. Discord starts an edit from
//! what it shows, and sends back what it shows of the files and flags, so a
//! change made to one of them would reach the server.

use super::PluginProxyInterceptor;
use dexplugin::runtime::ViewChanges;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use tracing::error;

/// Who is signed in, which the server says as a session begins.
#[derive(Default)]
pub(super) struct OwnUser {
    id: Mutex<Option<String>>,
    /// Whether a running plugin may change how messages look.
    wanted: AtomicBool,
    /// Whether a resumed session was refused to be told who is signed in.
    asked: AtomicBool,
}

impl OwnUser {
    pub(super) fn want(&self, wanted: bool) {
        self.wanted.store(wanted, Ordering::SeqCst);
    }

    /// A session is being signed in: who it is for is not known yet.
    pub(super) fn signing_in(&self) {
        *self.lock() = None;
        self.asked.store(false, Ordering::SeqCst);
    }

    /// Take who is signed in from `text`, a message of the server, if it says.
    pub(super) fn note(&self, text: &str) {
        #[derive(serde::Deserialize)]
        struct Frame {
            t: Option<String>,
            d: Option<Data>,
        }
        #[derive(serde::Deserialize)]
        struct Data {
            user: Option<User>,
        }
        #[derive(serde::Deserialize)]
        struct User {
            id: String,
        }
        if !text.contains("\"READY\"") {
            return;
        }
        let Ok(frame) = serde_json::from_str::<Frame>(text) else {
            return;
        };
        if frame.t.as_deref() != Some("READY") {
            return;
        }
        if let Some(user) = frame.d.and_then(|data| data.user) {
            *self.lock() = Some(user.id);
        }
    }

    /// Whether a plugin needs to know who is signed in and does not: true once
    /// for each sign-in.
    pub(super) fn take_sign_in_request(&self) -> bool {
        self.wanted.load(Ordering::SeqCst)
            && self.lock().is_none()
            && !self.asked.swap(true, Ordering::SeqCst)
    }

    /// Who is signed in, while a plugin may change how messages look.
    fn watched(&self) -> Option<String> {
        if !self.wanted.load(Ordering::SeqCst) {
            return None;
        }
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.id.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What plugins made of one message.
#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Same,
    Changed,
    Hidden,
}

/// What is to be given to the client for a frame.
pub(super) enum Shown {
    AsItIs,
    Instead(String),
    Nothing,
}

/// Whether plugins may be asked about `message`: one with an author who is not
/// the user.
fn anothers(message: &Value, own: &str) -> bool {
    message["id"].is_string() && message["author"]["id"].as_str().is_some_and(|id| id != own)
}

/// The message `message` quotes, if it is someone else's.
fn quoted<'a>(message: &'a mut Value, own: &str) -> Option<&'a mut Value> {
    let quoted = message.get_mut("referenced_message")?;
    anothers(quoted, own).then_some(quoted)
}

impl PluginProxyInterceptor {
    /// A frame of a new or changed message as plugins have it shown.
    pub(super) async fn view_frame(&self, text: &str) -> Shown {
        let Some(own) = self.own.watched() else {
            return Shown::AsItIs;
        };
        if !text.contains("MESSAGE_CREATE") && !text.contains("MESSAGE_UPDATE") {
            return Shown::AsItIs;
        }
        let Ok(mut frame) = serde_json::from_str::<Value>(text) else {
            return Shown::AsItIs;
        };
        let created = match frame["t"].as_str() {
            Some("MESSAGE_CREATE") => true,
            Some("MESSAGE_UPDATE") => false,
            _ => return Shown::AsItIs,
        };
        let Some(data) = frame.get_mut("d") else {
            return Shown::AsItIs;
        };

        let mut changed = false;
        if let Some(quoted) = quoted(data, &own) {
            let fates = self.view(&mut [quoted]).await;
            if fates.first() == Some(&Fate::Hidden) {
                ViewChanges::blank(quoted);
            }
            changed = fates.iter().any(|fate| *fate != Fate::Same);
        }
        if anothers(data, &own) {
            match self.view(&mut [data]).await.first() {
                // The client never had a new one; one it has is left empty.
                Some(Fate::Hidden) if created => return Shown::Nothing,
                Some(Fate::Hidden) => {
                    ViewChanges::blank(data);
                    changed = true;
                }
                Some(Fate::Changed) => changed = true,
                _ => {}
            }
        }
        if changed {
            Shown::Instead(frame.to_string())
        } else {
            Shown::AsItIs
        }
    }

    /// A channel's history as plugins have it shown; `None` where unchanged.
    pub(super) async fn view_history(&self, body: &[u8]) -> Option<Vec<u8>> {
        let own = self.own.watched()?;
        let mut page: Vec<Value> = serde_json::from_slice(body).ok()?;

        let mut quotes: Vec<&mut Value> = (page.iter_mut())
            .filter_map(|message| quoted(message, &own))
            .collect();
        let mut changed = false;
        for (fate, quote) in (self.view(&mut quotes).await.into_iter()).zip(quotes) {
            if fate == Fate::Hidden {
                ViewChanges::blank(quote);
            }
            changed |= fate != Fate::Same;
        }

        let mut others: Vec<&mut Value> = (page.iter_mut())
            .filter(|message| anothers(message, &own))
            .collect();
        let fates = self.view(&mut others).await;
        changed |= fates.iter().any(|fate| *fate != Fate::Same);
        if !changed {
            return None;
        }

        let hidden: Vec<Value> = (others.iter().zip(&fates))
            .filter(|(_, fate)| **fate == Fate::Hidden)
            .map(|(message, _)| message["id"].clone())
            .collect();
        // The client asks for what is older than the oldest it was given, so
        // that one stays, with nothing in it.
        let number = |message: &Value| message["id"].as_str()?.parse::<u64>().ok();
        let oldest = page.iter().filter_map(number).min();
        page.retain_mut(|message| {
            if !hidden.contains(&message["id"]) {
                return true;
            }
            let stays = number(message) == oldest;
            if stays {
                ViewChanges::blank(message);
            }
            stays
        });
        serde_json::to_vec(&page).ok()
    }

    /// Ask the plugins how `messages` are to look, each seeing what the ones
    /// before it made of them, and make the changes.
    async fn view(&self, messages: &mut [&mut Value]) -> Vec<Fate> {
        let mut fates = vec![Fate::Same; messages.len()];
        if messages.is_empty() {
            return fates;
        }
        for plugin in self.instances(|slot| slot.views_messages).await {
            let mut plugin = plugin.lock().await;
            if !plugin.takes_message_view() {
                continue;
            }
            let asked: Vec<usize> = (0..messages.len())
                .filter(|&at| fates[at] != Fate::Hidden)
                .collect();
            if asked.is_empty() {
                break;
            }
            let shown: Vec<&Value> = asked.iter().map(|&at| &*messages[at]).collect();
            let answers = match plugin.on_message_view(&shown).await {
                Ok(answers) => answers,
                Err(e) => {
                    error!(
                        plugin = %plugin.manifest_name(),
                        "Plugin failed on messages being shown: {e}"
                    );
                    continue;
                }
            };
            for (at, answer) in asked.into_iter().zip(answers) {
                let Some(changes) = answer else {
                    continue;
                };
                if changes.hide {
                    fates[at] = Fate::Hidden;
                } else {
                    let before = messages[at].clone();
                    changes.apply(messages[at]);
                    if *messages[at] != before {
                        fates[at] = Fate::Changed;
                    }
                }
            }
        }
        fates
    }
}
