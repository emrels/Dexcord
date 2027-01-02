//! What the running plugins make of the traffic.

use super::PluginProxyInterceptor;
use crate::intercept::{
    BoxFuture, FullState, GatewayDirection, GatewayMessage, InterceptAction, ProxyInterceptor,
    RestRequest, RestRequestAction, RestResponse, RestResponseAction,
};
use crate::outgoing::{self, Draft};
use crate::plugin_view;
use crate::presence::{client_op, IDENTIFY, PRESENCE, RESUME};
use dexplugin::runtime::{told_first, without_kept, SendVerdict};
use std::sync::atomic::Ordering;
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, error};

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
            // Message events are told as the frame goes through.
            let tells = !plugin_view::is_message_event(text)
                && !plugin_view::carries_token(GatewayDirection::ServerToClient, text);
            let first = told_first(text);
            if tells && first {
                self.tell_notice(text).await;
            }
            self.take_in(text);
            if tells && !first {
                self.tell_notice(text).await;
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

    fn due_client_message(&self) -> BoxFuture<'_, Option<Message>> {
        Box::pin(async move {
            let due = self.presence_due().await?;
            Some(Message::Text(due))
        })
    }

    fn on_gateway_message(&self, msg: GatewayMessage) -> BoxFuture<'_, InterceptAction<Message>> {
        Box::pin(async move {
            let mut current_frame = msg.frame;
            let Message::Text(text) = &current_frame else {
                return InterceptAction::Modify(current_frame);
            };
            if msg.direction == GatewayDirection::ClientToServer {
                match client_op(text) {
                    Some(IDENTIFY) => {
                        // Before the server can answer it.
                        self.directory.signing_in();
                        self.forget_presence().await;
                    }
                    Some(RESUME) => self.presence_may_be_lost().await,
                    Some(PRESENCE) => {
                        current_frame = Message::Text(self.presence_out(text).await);
                    }
                    _ => {}
                }
                return InterceptAction::Modify(current_frame);
            }
            if plugin_view::carries_token(msg.direction, text) {
                return InterceptAction::Modify(current_frame);
            }

            // Every script is told of every deletion, also of what one before
            // it keeps; what any of them keeps is taken out at the end.
            let mut kept = Vec::new();
            let mut past = false;
            for plugin in self.instances(|slot| slot.reads_gateway).await {
                let mut plugin = plugin.lock().await;
                if !plugin.hears_gateway() {
                    continue;
                }
                match plugin.kept_of("s2c", text).await {
                    Ok(ids) => kept.extend(ids),
                    Err(e) => error!(
                        plugin = %plugin.manifest_name(),
                        "Plugin failed on an event: {e}"
                    ),
                }
                // One may have begun to listen since it started.
                past |= plugin.hears_past_messages();
            }
            if past {
                self.history.set_wanted(true);
            }
            // After the scripts: they are told what was there before it.
            self.history.apply(text);
            if !kept.is_empty() {
                let rest = without_kept(text, &kept);
                if rest.is_empty() {
                    debug!("Plugins kept what a frame deletes");
                    return InterceptAction::Suppress;
                }
                current_frame = Message::Text(rest);
            }

            InterceptAction::Modify(current_frame)
        })
    }

    fn on_rest_response<'a>(
        &'a self,
        req: &'a RestRequest,
        resp: RestResponse,
    ) -> BoxFuture<'a, RestResponseAction> {
        Box::pin(async move {
            // Read, never changed: a channel's history says what its messages
            // are, for when one is deleted or edited.
            if resp.status == 200 && plugin_view::is_history(req) {
                self.history.take_history(&resp.body);
            }
            RestResponseAction::Pass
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
            for plugin in self.instances(|slot| slot.reads_rest).await {
                let mut plugin = plugin.lock().await;
                // A script is given a message on its way out, never a request.
                if !plugin.takes_message_send() {
                    continue;
                }
                let Some(draft) = Draft::read(&current_req) else {
                    continue;
                };
                match plugin.on_message_send(&draft.message).await {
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
            }

            RestRequestAction::Modify(current_req)
        })
    }
}
