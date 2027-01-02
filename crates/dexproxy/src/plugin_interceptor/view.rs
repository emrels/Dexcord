//! How the messages given to the client are to look, as plugins have it. What
//! they really say is remembered, for when one is edited: see [`originals`].
//!
//! [`originals`]: super::originals

use super::PluginProxyInterceptor;
use crate::intercept::RestRequest;
use dexplugin::runtime::ViewChanges;
use serde_json::Value;
use tracing::error;

/// What plugins made of one message.
#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Kept,
    Hidden,
}

/// What is to be given to the client for a frame.
pub(super) enum Shown {
    AsItIs,
    Instead(String),
    Nothing,
}

/// Whether plugins may be asked about `message`: a whole one. An update of a
/// part of it, such as its previews, names no author or no text.
fn whole(message: &Value) -> bool {
    message["id"].is_string()
        && message["author"]["id"].is_string()
        && message["content"].is_string()
}

/// The message `message` quotes, if it comes whole.
fn quoted(message: &mut Value) -> Option<&mut Value> {
    let quoted = message.get_mut("referenced_message")?;
    whole(quoted).then_some(quoted)
}

impl PluginProxyInterceptor {
    /// Whether messages are to be looked at: a plugin may change them, or the
    /// client shows changed ones and may now be given them as they are.
    async fn views(&self) -> bool {
        !self.originals.is_empty()
            || self
                .plugins
                .read()
                .await
                .iter()
                .any(|slot| slot.views_messages)
    }

    /// A frame of a new or changed message as plugins have it shown.
    pub(super) async fn view_frame(&self, text: &str) -> Shown {
        let about = text.contains("MESSAGE_CREATE") || text.contains("MESSAGE_UPDATE");
        if !about || !self.views().await {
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
        let sent = data.clone();
        self.view_quote(data).await;
        if whole(data) {
            let fate = self.view(&mut [data]).await;
            if fate.first() == Some(&Fate::Hidden) {
                // One this client sent, or may already have, is left empty.
                if created && !self.originals.sent_here(data) {
                    return Shown::Nothing;
                }
                ViewChanges::blank(data);
            }
            if !self.originals.record(&sent, data, true) {
                *data = sent.clone();
            }
        }
        if *data == sent {
            Shown::AsItIs
        } else {
            Shown::Instead(frame.to_string())
        }
    }

    /// The answer to sending or editing a message, which the client shows.
    pub(super) async fn view_answer(&self, body: &[u8]) -> Option<Vec<u8>> {
        if !self.views().await {
            return None;
        }
        let mut data: Value = serde_json::from_slice(body).ok()?;
        let sent = data.clone();
        self.view_quote(&mut data).await;
        if whole(&data) {
            if self.view(&mut [&mut data]).await.first() == Some(&Fate::Hidden) {
                ViewChanges::blank(&mut data);
            }
            if !self.originals.record(&sent, &data, true) {
                data = sent.clone();
            }
        }
        (data != sent).then(|| data.to_string().into_bytes())
    }

    /// A channel's history as plugins have it shown; `None` where unchanged.
    pub(super) async fn view_history(&self, req: &RestRequest, body: &[u8]) -> Option<Vec<u8>> {
        if !self.views().await {
            return None;
        }
        let mut page: Vec<Value> = serde_json::from_slice(body).ok()?;
        let sent = page.clone();

        let mut quotes: Vec<&mut Value> = page.iter_mut().filter_map(quoted).collect();
        let fates = self.view(&mut quotes).await;
        for (quote, fate) in quotes.into_iter().zip(fates) {
            if fate == Fate::Hidden {
                ViewChanges::blank(quote);
            }
        }
        for (message, was) in page.iter().zip(&sent) {
            let (quote, was) = (&message["referenced_message"], &was["referenced_message"]);
            if quote != was {
                self.originals.record(was, quote, false);
            }
        }

        let mut asked: Vec<&mut Value> = page.iter_mut().filter(|message| whole(message)).collect();
        let fates = self.view(&mut asked).await;
        let hidden: Vec<Value> = (asked.iter().zip(fates))
            .filter(|(_, fate)| *fate == Fate::Hidden)
            .map(|(message, _)| message["id"].clone())
            .collect();
        // The client asks for what is older than the oldest it was given, so
        // that one stays, with nothing in it.
        let number = |message: &Value| message["id"].as_str()?.parse::<u64>().ok();
        let oldest = page.iter().filter_map(number).min();
        for message in &mut page {
            if hidden.contains(&message["id"]) && number(message) == oldest {
                ViewChanges::blank(message);
            }
        }
        for (message, was) in page.iter_mut().zip(&sent) {
            let taken_out = hidden.contains(&message["id"]) && number(message) != oldest;
            if !taken_out && whole(was) && !self.originals.record(was, message, true) {
                *message = was.clone();
            }
        }
        page.retain(|message| !hidden.contains(&message["id"]) || number(message) == oldest);

        if page == sent {
            return None;
        }
        tracing::debug!(uri = %req.uri.split('?').next().unwrap_or_default(), "History shown otherwise");
        serde_json::to_vec(&page).ok()
    }

    /// Have the message `data` quotes shown as plugins have it.
    async fn view_quote(&self, data: &mut Value) {
        let Some(quote) = quoted(data) else {
            return;
        };
        let was = quote.clone();
        if self.view(&mut [quote]).await.first() == Some(&Fate::Hidden) {
            ViewChanges::blank(quote);
        }
        if !self.originals.record(&was, quote, false) {
            *quote = was;
        }
    }

    /// Ask the plugins how `messages` are to look, each seeing what the ones
    /// before it made of them, and make the changes.
    async fn view(&self, messages: &mut [&mut Value]) -> Vec<Fate> {
        let mut fates = vec![Fate::Kept; messages.len()];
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
                match answer {
                    Some(changes) if changes.hide => fates[at] = Fate::Hidden,
                    Some(changes) => changes.apply(messages[at]),
                    None => {}
                }
            }
        }
        fates
    }
}
