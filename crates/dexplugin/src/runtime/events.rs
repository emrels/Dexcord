//! What a running plugin is told: traffic, presses and requests.

use super::instance::{PluginInstance, MAX_FAILURES};
use super::SharedScene;
use super::{GATEWAY_MESSAGE_EXPORT, REST_REQUEST_EXPORT, REST_RESPONSE_EXPORT, UI_EVENT_EXPORT};
use crate::script::{keeps, refused_keep, verdict, MessageEvent, SendVerdict};
use dexcore::scene::{COMPOSER_SLOT, MENU_CLOSED, MENU_PRESS, TITLE_BAR_SLOT};
use dexcore::DexResult;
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
        if self.store.data().script.is_some() {
            return self.script_gateway_message(direction, payload).await;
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

    /// Give a script plugin the events in a frame. It can only keep a deleted
    /// message; every other frame goes on as it is.
    async fn script_gateway_message(
        &mut self,
        direction: &str,
        payload: &str,
    ) -> DexResult<String> {
        let event = (direction == "s2c")
            .then(|| MessageEvent::parse(payload))
            .flatten()
            .filter(|event| {
                let script = self.store.data().script.as_ref();
                script.is_some_and(|script| script.subscribes(event.name))
            });
        let Some(event) = event else {
            return Ok(payload.to_string());
        };
        let may_keep = (self.store.data().script.as_ref()).is_some_and(|script| script.may_keep());
        let mut kept = Vec::new();
        for (id, mut data) in event.data() {
            // The engine refuses `keep()` without it; only this decides.
            if event.name == "messageDelete" {
                data["mayKeep"] = may_keep.into();
            }
            let data = data.to_string();
            let bytes = data.len();
            let answer = self
                .call_sized::<(String, String), (String,)>(
                    "dispatch",
                    (event.name.to_string(), data),
                    bytes,
                )
                .await;
            match answer {
                Ok((answer,)) => {
                    if event.name == "messageDelete" && may_keep && keeps(&answer) {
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
        if kept.is_empty() {
            return Ok(payload.to_string());
        }
        Ok(event.without(&kept).unwrap_or_default())
    }

    /// Whether this is a script that is asked about messages being sent.
    pub fn takes_message_send(&self) -> bool {
        self.failures < MAX_FAILURES
            && (self.store.data().script.as_ref())
                .is_some_and(|script| script.subscribes("messageSend"))
    }

    /// Ask a script about a message the user is sending or editing.
    pub async fn on_message_send(
        &mut self,
        channel_id: &str,
        editing: bool,
        content: &str,
    ) -> DexResult<SendVerdict> {
        let data = serde_json::json!({
            "channelId": channel_id,
            "editing": editing,
            "content": content,
        })
        .to_string();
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
