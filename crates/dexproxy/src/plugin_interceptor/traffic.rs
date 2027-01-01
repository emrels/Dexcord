//! What the running plugins make of the traffic.

use super::PluginProxyInterceptor;
use crate::intercept::{
    BoxFuture, FullState, GatewayDirection, GatewayMessage, InterceptAction, ProxyInterceptor,
    RestRequest, RestRequestAction, RestResponse, RestResponseAction,
};
use crate::outgoing::{self, Draft};
use crate::plugin_view;
use crate::presence::{client_op, IDENTIFY, PRESENCE, RESUME};
use base64::Engine as _;
use dexplugin::runtime::{without_kept, SendVerdict};
use std::sync::atomic::Ordering;
use tracing::{debug, error, info};

impl ProxyInterceptor for PluginProxyInterceptor {
    fn reads_server_messages(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let plugins = self.plugins.read().await;
            plugins
                .iter()
                .any(|slot| slot.reads_gateway || slot.asks_directory)
        })
    }

    fn observe_server_message<'a>(&'a self, text: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if !self.directory_wanted.load(Ordering::SeqCst) {
                return;
            }
            let signed_in = self.directory.apply(text);
            // The last plugin that may ask can have gone meanwhile.
            if !self.directory_wanted.load(Ordering::SeqCst) {
                self.directory.clear();
            } else if signed_in {
                let counts = self.directory.counts();
                info!(
                    guilds = counts.guilds,
                    channels = counts.channels,
                    users = counts.users,
                    members = counts.members,
                    "Directory filled by a sign-in"
                );
            }
        })
    }

    fn full_state(&self) -> BoxFuture<'_, FullState> {
        Box::pin(async move {
            if !self.directory_wanted.load(Ordering::SeqCst) {
                FullState::NotWanted
            } else if self.directory_asked.load(Ordering::SeqCst) {
                FullState::Asked
            } else {
                FullState::Unasked
            }
        })
    }

    fn asked_full_state(&self) {
        self.directory_asked.store(true, Ordering::SeqCst);
    }

    fn due_client_message(&self) -> BoxFuture<'_, Option<tokio_tungstenite::tungstenite::Message>> {
        Box::pin(async move {
            let due = self.presence_due().await?;
            Some(tokio_tungstenite::tungstenite::Message::Text(due))
        })
    }

    fn on_gateway_message(
        &self,
        msg: GatewayMessage,
    ) -> BoxFuture<'_, InterceptAction<tokio_tungstenite::tungstenite::Message>> {
        Box::pin(async move {
            let mut current_frame = msg.frame;
            let plugins = self.instances(|slot| slot.reads_gateway).await;

            // Close/frame messages bypass plugin interception.
            if matches!(
                current_frame,
                tokio_tungstenite::tungstenite::Message::Close(_)
                    | tokio_tungstenite::tungstenite::Message::Frame(_)
            ) {
                return InterceptAction::Modify(current_frame);
            }
            if let tokio_tungstenite::tungstenite::Message::Text(text) = &current_frame {
                let op = match msg.direction {
                    GatewayDirection::ClientToServer => client_op(text),
                    GatewayDirection::ServerToClient => None,
                };
                match op {
                    Some(IDENTIFY) => self.forget_presence().await,
                    Some(RESUME) => self.presence_may_be_lost().await,
                    _ => {}
                }
                if plugin_view::carries_token(msg.direction, text) {
                    return InterceptAction::Modify(current_frame);
                }
                if op == Some(PRESENCE) {
                    let out = self.presence_out(text).await;
                    current_frame = tokio_tungstenite::tungstenite::Message::Text(out);
                }
            }

            // Every script is told of every deletion, also of what one before
            // it keeps; what any of them keeps is taken out at the end.
            let mut kept = Vec::new();
            for plugin_lock in plugins {
                let mut plugin = plugin_lock.lock().await;

                // Check if plugin exports on-gateway-message
                if !plugin.has_export(dexplugin::runtime::GATEWAY_MESSAGE_EXPORT) {
                    continue;
                }

                let direction = match msg.direction {
                    GatewayDirection::ClientToServer => "c2s",
                    GatewayDirection::ServerToClient => "s2c",
                };

                // Serialize frame to string for the plugin
                let payload = match &current_frame {
                    tokio_tungstenite::tungstenite::Message::Text(text) => text.clone(),
                    // Compressed: a plugin cannot read it as it is, and unpacked
                    // it can carry tokens.
                    tokio_tungstenite::tungstenite::Message::Binary(_) => String::new(),
                    tokio_tungstenite::tungstenite::Message::Ping(p) => {
                        base64::engine::general_purpose::STANDARD.encode(p)
                    }
                    tokio_tungstenite::tungstenite::Message::Pong(p) => {
                        base64::engine::general_purpose::STANDARD.encode(p)
                    }
                    tokio_tungstenite::tungstenite::Message::Close(_)
                    | tokio_tungstenite::tungstenite::Message::Frame(_) => {
                        return InterceptAction::Modify(current_frame);
                    }
                };

                if plugin.is_script() {
                    match plugin.kept_of(direction, &payload).await {
                        Ok(ids) => kept.extend(ids),
                        Err(e) => error!(
                            plugin = %plugin.manifest_name(),
                            "Plugin error in on-gateway-message: {}", e
                        ),
                    }
                    continue;
                }

                match plugin.on_gateway_message(direction, &payload).await {
                    Ok(result) => {
                        // A plugin is not shown a binary frame, so it cannot
                        // replace one.
                        if matches!(
                            current_frame,
                            tokio_tungstenite::tungstenite::Message::Binary(_)
                        ) {
                            continue;
                        }
                        if result.is_empty() {
                            if matches!(
                                current_frame,
                                tokio_tungstenite::tungstenite::Message::Text(_)
                            ) {
                                // Empty string suppresses text frames.
                                debug!(
                                    plugin = %plugin.manifest_name(),
                                    "Plugin suppressed Gateway frame"
                                );
                                return InterceptAction::Suppress;
                            }
                            // Non-text frames are base64-encoded, so an empty
                            // result is ambiguous with an empty payload; keep
                            // the frame rather than dropping a control frame.
                            continue;
                        }
                        match &current_frame {
                            tokio_tungstenite::tungstenite::Message::Text(_) => {
                                current_frame =
                                    tokio_tungstenite::tungstenite::Message::Text(result);
                            }
                            tokio_tungstenite::tungstenite::Message::Ping(_) => {
                                match base64::engine::general_purpose::STANDARD.decode(result) {
                                    Ok(bytes) => {
                                        current_frame =
                                            tokio_tungstenite::tungstenite::Message::Ping(bytes);
                                    }
                                    Err(e) => {
                                        error!(
                                            plugin = %plugin.manifest_name(),
                                            "Plugin returned invalid base64 for Ping Gateway frame: {e}"
                                        );
                                    }
                                }
                            }
                            tokio_tungstenite::tungstenite::Message::Pong(_) => {
                                match base64::engine::general_purpose::STANDARD.decode(result) {
                                    Ok(bytes) => {
                                        current_frame =
                                            tokio_tungstenite::tungstenite::Message::Pong(bytes);
                                    }
                                    Err(e) => {
                                        error!(
                                            plugin = %plugin.manifest_name(),
                                            "Plugin returned invalid base64 for Pong Gateway frame: {e}"
                                        );
                                    }
                                }
                            }
                            tokio_tungstenite::tungstenite::Message::Binary(_)
                            | tokio_tungstenite::tungstenite::Message::Close(_)
                            | tokio_tungstenite::tungstenite::Message::Frame(_) => {}
                        }
                    }
                    Err(e) => {
                        error!(
                            plugin = %plugin.manifest_name(),
                            "Plugin error in on-gateway-message: {}", e
                        );
                        // Continue with other plugins
                    }
                }
            }

            if let tokio_tungstenite::tungstenite::Message::Text(text) = &current_frame {
                if !kept.is_empty() {
                    let rest = without_kept(text, &kept);
                    if rest.is_empty() {
                        debug!("Plugins kept what a frame deletes");
                        return InterceptAction::Suppress;
                    }
                    current_frame = tokio_tungstenite::tungstenite::Message::Text(rest);
                }
            }

            InterceptAction::Modify(current_frame)
        })
    }

    fn on_rest_request(&self, req: RestRequest) -> BoxFuture<'_, RestRequestAction> {
        Box::pin(async move {
            // First, so that no plugin is shown what is not sent.
            if let Some(what) = outgoing::blockable(&req) {
                for plugin in self.instances(|slot| slot.reads_rest).await {
                    let plugin = plugin.lock().await;
                    if plugin.blocks(what) {
                        debug!(plugin = %plugin.manifest_name(), ?what, "Request blocked");
                        return RestRequestAction::Respond(outgoing::blocked());
                    }
                }
            }
            if plugin_view::is_private(&req) {
                return RestRequestAction::Pass;
            }
            let mut current_req = req;
            let plugins = self.instances(|slot| slot.reads_rest).await;

            for plugin_lock in plugins {
                let mut plugin = plugin_lock.lock().await;

                // A script is given a message on its way out, never a request.
                if plugin.takes_message_send() {
                    let Some(draft) = Draft::read(&current_req) else {
                        continue;
                    };
                    let verdict = plugin.on_message_send(&draft.message).await;
                    match verdict {
                        Ok(SendVerdict::Unchanged) => {}
                        Ok(SendVerdict::Changed(changes)) => {
                            draft.write(&mut current_req, changes);
                        }
                        Ok(SendVerdict::Cancelled) => {
                            return RestRequestAction::Respond(outgoing::stopped());
                        }
                        Err(e) => {
                            error!(
                                plugin = %plugin.manifest_name(),
                                "Plugin error on a message being sent: {}", e
                            );
                        }
                    }
                    continue;
                }

                if !plugin.has_export(dexplugin::runtime::REST_REQUEST_EXPORT) {
                    continue;
                }

                let request_json = plugin_view::request_json(&current_req);
                match plugin.on_rest_request(&request_json).await {
                    // Empty means no change
                    Ok(result) if result.is_empty() => {}
                    Ok(result) => {
                        if let Err(e) = plugin_view::apply_request(&mut current_req, &result) {
                            error!(
                                plugin = %plugin.manifest_name(),
                                "Failed to parse modified REST request: {}", e
                            );
                        }
                    }
                    Err(e) => {
                        error!(
                            plugin = %plugin.manifest_name(),
                            "Plugin error in on-rest-request: {}", e
                        );
                    }
                }
            }

            RestRequestAction::Modify(current_req)
        })
    }

    fn on_rest_response<'a>(
        &'a self,
        req: &'a RestRequest,
        resp: RestResponse,
    ) -> BoxFuture<'a, RestResponseAction> {
        Box::pin(async move {
            if plugin_view::is_private_answer(req, &resp) {
                return RestResponseAction::Pass;
            }
            let mut current_resp = resp;
            let plugins = self.instances(|slot| slot.reads_rest).await;

            for plugin_lock in plugins {
                let mut plugin = plugin_lock.lock().await;

                if !plugin.has_export(dexplugin::runtime::REST_RESPONSE_EXPORT) {
                    continue;
                }

                let response_json = plugin_view::response_json(&current_resp);
                match plugin.on_rest_response(&response_json).await {
                    // Empty means no change
                    Ok(result) if result.is_empty() => {}
                    Ok(result) => {
                        if let Err(e) = plugin_view::apply_response(&mut current_resp, &result) {
                            error!(
                                plugin = %plugin.manifest_name(),
                                "Failed to parse modified REST response: {}", e
                            );
                        }
                    }
                    Err(e) => {
                        error!(
                            plugin = %plugin.manifest_name(),
                            "Plugin error in on-rest-response: {}", e
                        );
                    }
                }
            }

            RestResponseAction::Modify(current_resp)
        })
    }
}
