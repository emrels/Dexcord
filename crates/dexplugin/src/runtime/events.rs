//! What a running plugin is told: traffic, presses and requests.

use super::instance::{PluginInstance, MAX_FAILURES};
use super::SharedScene;
use super::{GATEWAY_MESSAGE_EXPORT, REST_REQUEST_EXPORT, REST_RESPONSE_EXPORT, UI_EVENT_EXPORT};
use crate::script::presence;
use crate::script::{
    keeps, refused_keep, verdict, without_kept, Blockable, GatewayEvent, SendDraft, SendVerdict,
};
use crate::script::{Presence, PresenceChanges};
use dexcore::scene::{COMPOSER_SLOT, MENU_CLOSED, MENU_PRESS, TITLE_BAR_SLOT};
use dexcore::{DexError, DexResult};
use tokio::time::Instant;
use tracing::{error, warn};

impl PluginInstance {
    /// Invoke `on-gateway-message` (`direction` is `"c2s"` or `"s2c"`).
    ///
    /// An empty returned string means the frame should be suppressed.
    pub async fn on_gateway_message(
        &mut self,
        direction: &str,
        payload: &str,
    ) -> DexResult<String> {
        if self.is_script() {
            // It can only keep a deleted message; every other frame goes on as
            // it is.
            let kept = self.kept_of(direction, payload).await?;
            return Ok(without_kept(payload, &kept));
        }
        let (out,) = self
            .call_sized::<(String, String), (String,)>(
                GATEWAY_MESSAGE_EXPORT,
                (direction.to_string(), payload.to_string()),
                payload.len(),
            )
            .await?;
        Ok(out)
    }

    /// Whether the plugin is a script rather than a component.
    pub fn is_script(&self) -> bool {
        self.store.data().script.is_some()
    }

    /// Give a script plugin the events in a frame; returns the ids of the
    /// messages it keeps.
    pub async fn kept_of(&mut self, direction: &str, payload: &str) -> DexResult<Vec<String>> {
        let script = self.store.data().script.as_ref();
        let event = script
            .filter(|_| direction == "s2c")
            .and_then(|script| GatewayEvent::parse(payload, |name| script.subscribes(name)));
        let Some(event) = event else {
            return Ok(Vec::new());
        };
        let may_keep = (self.store.data().script.as_ref()).is_some_and(|script| script.may_keep());
        let mut kept = Vec::new();
        let name = event.event.name;
        for (id, mut data) in event.told() {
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

    /// Whether this is a script that keeps Discord from sending `what`. That
    /// takes no call, so it holds while the plugin waits for its share of time.
    pub fn blocks(&self, what: Blockable) -> bool {
        self.failures < MAX_FAILURES
            && !self.stopped
            && (self.store.data().script.as_ref()).is_some_and(|script| script.blocks(what))
    }

    /// Whether this is a script that is asked about messages being sent.
    pub fn takes_message_send(&self) -> bool {
        self.failures < MAX_FAILURES
            && !self.stopped
            && !self.waits()
            && (self.store.data().script.as_ref())
                .is_some_and(|script| script.subscribes("messageSend"))
    }

    /// Ask a script about a message the user is sending or editing.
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

    /// Whether this is a script with a say in the user's presence. One that
    /// [waits](Self::waits) has it, but is not to be asked now.
    pub fn takes_presence_send(&self) -> bool {
        self.failures < MAX_FAILURES
            && !self.stopped
            && (self.store.data().script.as_ref())
                .is_some_and(|script| script.subscribes("presenceSend"))
    }

    /// Ask a script about the status and activities others are to see.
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
        (self.store.data_mut().script.as_mut())
            .is_some_and(|script| std::mem::take(&mut script.refresh_presence))
    }

    /// The handle under which the plugin's panels can be read at any time,
    /// also while the plugin is busy.
    pub fn scene(&self) -> SharedScene {
        self.store.data().scene.clone()
    }

    /// Invoke `on-ui-event` for a pressed button.
    pub async fn on_ui_event(&mut self, event_json: &str) -> DexResult<()> {
        if self.store.data().script.is_some() {
            return self.script_ui_event(event_json).await;
        }
        self.call_sized::<(String,), ()>(
            UI_EVENT_EXPORT,
            (event_json.to_string(),),
            event_json.len(),
        )
        .await
    }

    /// Tell a script which of its buttons was pressed, or that its menu was
    /// closed.
    async fn script_ui_event(&mut self, event_json: &str) -> DexResult<()> {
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
        self.call_sized::<(String, String), (String,)>("dispatch", (name.to_string(), data), bytes)
            .await?;
        Ok(())
    }

    /// When this plugin is next to be called for a timer, if at all.
    pub fn next_timer(&self) -> Option<Instant> {
        // One that waits is looked at again as time goes by.
        if self.failures >= MAX_FAILURES || self.stopped || self.waits() {
            return None;
        }
        let timers = &self.store.data().script.as_ref()?.timers;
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
            if let Some(script) = self.store.data_mut().script.as_mut() {
                script.timers.mark();
            }
            return self.restart().await;
        }
        let script = self.store.data_mut().script.as_mut();
        let ids = script.map_or_else(Vec::new, |script| script.timers.take_due());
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

    /// Whether it is a script that asked to be told before it is stopped, and
    /// still can be.
    pub fn wants_stop(&self) -> bool {
        self.failures < MAX_FAILURES
            && !self.poisoned
            && !self.stopped
            && (self.store.data().script.as_ref()).is_some_and(|script| script.subscribes("stop"))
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

    /// Invoke `on-rest-request`. An empty result leaves the request unchanged.
    pub async fn on_rest_request(&mut self, request_json: &str) -> DexResult<String> {
        let (out,) = self
            .call_sized::<(String,), (String,)>(
                REST_REQUEST_EXPORT,
                (request_json.to_string(),),
                request_json.len(),
            )
            .await?;
        Ok(out)
    }

    /// Invoke `on-rest-response`. An empty result leaves the response unchanged.
    pub async fn on_rest_response(&mut self, response_json: &str) -> DexResult<String> {
        let (out,) = self
            .call_sized::<(String,), (String,)>(
                REST_RESPONSE_EXPORT,
                (response_json.to_string(),),
                response_json.len(),
            )
            .await?;
        Ok(out)
    }
}
