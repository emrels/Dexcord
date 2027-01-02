//! What a running plugin is told: traffic, presses and requests.

use super::instance::{PluginInstance, MAX_FAILURES};
use super::SharedScene;
use crate::script::{
    keeps, refused_keep, verdict, Blockable, GatewayEvent, NameChange, SendDraft, SendVerdict,
    ViewChanges,
};
use crate::script::{people, presence, view};
use crate::script::{Presence, PresenceChanges};
use dexcore::scene::{COMPOSER_SLOT, MENU_CLOSED, MENU_PRESS, TITLE_BAR_SLOT};
use dexcore::{DexError, DexResult};
use serde_json::Value;
use tokio::time::Instant;
use tracing::{error, warn};

impl PluginInstance {
    /// Give the plugin the events in a frame; returns the ids of the
    /// messages it keeps.
    pub async fn kept_of(&mut self, direction: &str, payload: &str) -> DexResult<Vec<String>> {
        let script = &self.store.data().script;
        let event = (direction == "s2c")
            .then(|| GatewayEvent::parse(payload, |name| script.subscribes(name)))
            .flatten();
        let Some(event) = event else {
            return Ok(Vec::new());
        };
        let may_keep = self.store.data().script.may_keep();
        let mut kept = Vec::new();
        let name = event.event.name;
        for (id, mut data) in event.told() {
            event.recall(&id, &mut data, &self.store.data().history);
            // The engine refuses `keep()` without it; only this decides.
            if event.keeps() {
                data["mayKeep"] = may_keep.into();
            }
            let data = data.to_string();
            let bytes = data.len();
            let answer = self
                .call_sized::<(String, String), (String,)>(
                    "dispatch",
                    (name.to_string(), data),
                    bytes,
                )
                .await;
            match answer {
                Ok((answer,)) => {
                    if event.keeps() && may_keep && keeps(&answer) {
                        kept.push(id);
                    }
                    if !may_keep && refused_keep(&answer) {
                        let plugin = self.manifest_name();
                        warn!(%plugin, "keep() needs the permission \"messages.keep\"");
                    }
                }
                Err(e) if kept.is_empty() => return Err(e),
                // What is already kept stays so; the rest is deleted.
                Err(e) => {
                    error!("{e}");
                    break;
                }
            }
        }
        Ok(kept)
    }

    /// Whether it listens for what is done to a message, and so is to be told
    /// what the message said before.
    pub fn hears_past_messages(&self) -> bool {
        let script = &self.store.data().script;
        script.subscribes("messageDelete") || script.subscribes("messageUpdate")
    }

    /// Whether it keeps Discord from sending `what`. That
    /// takes no call, so it holds while the plugin waits for its share of time.
    pub fn blocks(&self, what: Blockable) -> bool {
        self.failures < MAX_FAILURES && !self.stopped && self.store.data().script.blocks(what)
    }

    /// Whether it is asked about messages being sent.
    pub fn takes_message_send(&self) -> bool {
        self.failures < MAX_FAILURES
            && !self.stopped
            && !self.waits()
            && self.store.data().script.subscribes("messageSend")
    }

    /// Ask about a message the user is sending or editing.
    pub async fn on_message_send(&mut self, draft: &SendDraft) -> DexResult<SendVerdict> {
        let data = serde_json::to_string(draft)
            .map_err(|e| DexError::plugin(format!("Failed to describe a message: {e}")))?;
        let bytes = data.len();
        let (answer,) = self
            .call_sized::<(String, String), (String,)>(
                "dispatch",
                ("messageSend".to_string(), data),
                bytes,
            )
            .await?;
        Ok(verdict(&answer).unwrap_or_else(|| {
            let plugin = self.manifest_name();
            warn!(%plugin, "Unreadable answer; the message goes out as it was");
            SendVerdict::Unchanged
        }))
    }

    /// Whether it has a say in how messages look. One that waits for its share
    /// of time is not asked, and they are shown as they are.
    pub fn takes_message_view(&self) -> bool {
        self.takes_events() && self.store.data().script.subscribes("messageView")
    }

    /// Ask how `messages`, each as Discord sends it, are to look. One entry
    /// for each, `None` where it stays as it is.
    pub async fn on_message_view(
        &mut self,
        messages: &[&Value],
    ) -> DexResult<Vec<Option<ViewChanges>>> {
        let shown: Vec<Value> = (messages.iter().copied()).filter_map(view::shown).collect();
        if shown.len() != messages.len() {
            return Err(DexError::plugin(
                "a message to be shown has no id".to_string(),
            ));
        }
        let data = Value::Array(shown).to_string();
        let bytes = data.len();
        let (answer,) = self
            .call_sized::<(String, String), (String,)>(
                "dispatch",
                ("messageView".to_string(), data),
                bytes,
            )
            .await?;
        Ok(view::changes(&answer, messages.len()).unwrap_or_else(|| {
            let plugin = self.manifest_name();
            warn!(%plugin, "Unreadable answer; the messages are shown as they are");
            vec![None; messages.len()]
        }))
    }

    /// Whether it has a say in the names shown: `event` is `userView` or
    /// `memberView`. One that waits for its share of time is not asked.
    pub fn takes_name_view(&self, event: &str) -> bool {
        self.takes_events() && self.store.data().script.subscribes(event)
    }

    /// Whether it is to have that say at all, now or once it is asked again.
    pub fn listens_for(&self, event: &str) -> bool {
        self.failures < MAX_FAILURES && !self.stopped && self.store.data().script.subscribes(event)
    }

    /// Ask which names `event`, `userView` or `memberView`, is to show: one
    /// answer for each of `shown`, `None` where it stays as it is.
    pub async fn on_name_view(
        &mut self,
        event: &str,
        shown: &[Value],
    ) -> DexResult<Vec<Option<NameChange>>> {
        let data = serde_json::to_string(shown)
            .map_err(|e| DexError::plugin(format!("names to be shown: {e}")))?;
        let bytes = data.len();
        let (answer,) = self
            .call_sized::<(String, String), (String,)>("dispatch", (event.to_string(), data), bytes)
            .await?;
        Ok(people::changes(&answer, shown.len()).unwrap_or_else(|| {
            let plugin = self.manifest_name();
            warn!(%plugin, "Unreadable answer; the names are shown as they are");
            vec![None; shown.len()]
        }))
    }

    /// Whether it has a say in the user's presence. One that
    /// [waits](Self::waits) has it, but is not to be asked now.
    pub fn takes_presence_send(&self) -> bool {
        self.failures < MAX_FAILURES
            && !self.stopped
            && self.store.data().script.subscribes("presenceSend")
    }

    /// Ask about the status and activities others are to see.
    pub async fn on_presence_send(&mut self, shown: &Presence) -> DexResult<PresenceChanges> {
        let data = serde_json::to_string(shown)
            .map_err(|e| DexError::plugin(format!("Failed to describe a presence: {e}")))?;
        let bytes = data.len();
        let (answer,) = self
            .call_sized::<(String, String), (String,)>(
                "dispatch",
                ("presenceSend".to_string(), data),
                bytes,
            )
            .await?;
        Ok(presence::changes(&answer).unwrap_or_else(|| {
            let plugin = self.manifest_name();
            warn!(%plugin, "Unreadable answer; the presence goes out as it was");
            PresenceChanges::default()
        }))
    }

    /// Whether the script asked since the last time to be asked about the
    /// presence again.
    pub fn take_presence_refresh(&mut self) -> bool {
        std::mem::take(&mut self.store.data_mut().script.refresh_presence)
    }

    /// The handle under which the plugin's panels can be read at any time,
    /// also while the plugin is busy.
    pub fn scene(&self) -> SharedScene {
        self.store.data().scene.clone()
    }

    /// Tell it which of its buttons was pressed, or that its menu was closed.
    pub async fn on_ui_event(&mut self, event_json: &str) -> DexResult<()> {
        let event: serde_json::Value = serde_json::from_str(event_json).unwrap_or_default();
        let number = event["button"].as_str().and_then(|b| b.parse::<u64>().ok());
        let (name, data) = match (event["panel"].as_str(), number) {
            (Some(TITLE_BAR_SLOT | COMPOSER_SLOT | MENU_PRESS), Some(button)) => {
                ("press", serde_json::json!({ "button": button }))
            }
            (Some(MENU_CLOSED), Some(opened)) => {
                ("menuClosed", serde_json::json!({ "opened": opened }))
            }
            _ => return Ok(()),
        };
        let data = data.to_string();
        let bytes = data.len();
        // Starting a failed plugin over forgets that it was pressed, so that
        // comes first.
        if self.poisoned && self.failures < MAX_FAILURES {
            self.restart().await?;
        }
        self.store.data_mut().script.pressed = name == "press";
        let told = self
            .call_sized::<(String, String), (String,)>("dispatch", (name.to_string(), data), bytes)
            .await;
        // What the handler left undone is not allowed later.
        self.store.data_mut().script.pressed = false;
        told?;
        Ok(())
    }

    /// When this plugin is next to be called for a timer, if at all.
    pub fn next_timer(&self) -> Option<Instant> {
        // One that waits is looked at again as time goes by.
        if self.failures >= MAX_FAILURES || self.stopped || self.waits() {
            return None;
        }
        let timers = &self.store.data().script.timers;
        if self.poisoned {
            timers.again()
        } else {
            timers.next()
        }
    }

    /// Run the timers that are due. Nothing happens before [`Self::next_timer`].
    pub async fn on_timers(&mut self) -> DexResult<()> {
        if self.next_timer().is_none_or(|next| next > Instant::now()) {
            return Ok(());
        }
        // A failed instance is replaced first, and its timers with it.
        if self.poisoned {
            self.store.data_mut().script.timers.mark();
            return self.restart().await;
        }
        let ids = self.store.data_mut().script.timers.take_due();
        if ids.is_empty() {
            return Ok(());
        }
        let data = serde_json::json!({ "ids": ids }).to_string();
        let bytes = data.len();
        self.call_sized::<(String, String), (String,)>(
            "dispatch",
            ("timer".to_string(), data),
            bytes,
        )
        .await?;
        Ok(())
    }

    /// Whether it asked to be told before it is stopped, and still can be.
    pub fn wants_stop(&self) -> bool {
        self.failures < MAX_FAILURES
            && !self.poisoned
            && !self.stopped
            && self.store.data().script.subscribes("stop")
    }

    /// Tell a plugin that wants to know that it is being stopped. It takes no
    /// events after this.
    pub async fn stop(&mut self) -> DexResult<()> {
        if !self.wants_stop() {
            return Ok(());
        }
        let told = self
            .call_sized::<(String, String), (String,)>(
                "dispatch",
                ("stop".to_string(), "{}".to_string()),
                0,
            )
            .await;
        self.stopped = true;
        told.map(|_| ())
    }

    /// A plugin told to stop is to go on after all. It starts over at once: it
    /// has put away what it had, and may show nothing that could call it again.
    pub async fn resume(&mut self) -> DexResult<()> {
        if !std::mem::take(&mut self.stopped) {
            return Ok(());
        }
        self.poisoned = true;
        self.restart().await
    }
}
