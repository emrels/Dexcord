//! Plugin proxy interceptor that bridges proxy hooks to WASM plugin exports.

use crate::intercept::{
    BoxFuture, GatewayDirection, GatewayMessage, InterceptAction, ProxyInterceptor, RestRequest,
    RestRequestAction, RestResponse, RestResponseAction,
};
use crate::outgoing::{self, Draft};
use crate::plugin_view;
use base64::Engine as _;
use dexcore::scene::{PluginScene, UiEvent};
use dexcore::DexResult;
use dexplugin::capability::{Capability, CapabilitySet};
use dexplugin::manifest::LoadedPlugin;
use dexplugin::runtime::{
    PluginInstance, PluginRuntime, RuntimeOptions, SendVerdict, SharedScene, UI_EVENT_EXPORT,
};
use dexplugin::storage::PluginStorages;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};
use tracing::{debug, error, warn};

/// Bridge between the proxy layer and the plugin runtime.
///
/// Holds instantiated plugins and forwards interception events to their
/// exported functions (`on-gateway-message`, `on-rest-request`, `on-rest-response`).
pub struct PluginProxyInterceptor {
    /// Running plugin instances that have the `gateway` or `rest` capability.
    plugins: RwLock<Vec<Slot>>,
    /// What script plugins store, kept across their restarts.
    storages: PluginStorages,
}

/// One running plugin.
#[derive(Clone)]
struct Slot {
    instance: Arc<Mutex<PluginInstance>>,
    name: String,
    scene: SharedScene,
    /// Whether it may see Gateway messages.
    reads_gateway: bool,
    /// Whether it may see REST requests and answers.
    reads_rest: bool,
    /// What it was started from; `None` for one handed in as an instance.
    origin: Option<Arc<Origin>>,
}

#[derive(PartialEq)]
struct Origin {
    wasm: Vec<u8>,
    settings: HashMap<String, String>,
    capabilities: Vec<Capability>,
    entry: String,
}

impl PluginProxyInterceptor {
    /// Create a new interceptor with no plugins.
    pub fn new() -> Self {
        Self {
            plugins: RwLock::new(Vec::new()),
            storages: PluginStorages::default(),
        }
    }

    /// Keep what script plugins store in their folders instead of in memory
    /// only. Call before [`Self::sync`].
    pub fn with_storage_on_disk(mut self) -> Self {
        self.storages = PluginStorages::on_disk();
        self
    }

    /// Add a plugin instance to the interceptor.
    pub fn add_plugin(&mut self, instance: PluginInstance) {
        let slot = Slot {
            reads_gateway: instance.has_capability(Capability::Gateway),
            reads_rest: instance.has_capability(Capability::Rest),
            name: instance.manifest_name().to_string(),
            scene: instance.scene(),
            instance: Arc::new(Mutex::new(instance)),
            origin: None,
        };
        self.plugins.get_mut().push(slot);
    }

    /// Remove a plugin by manifest name.
    pub fn remove_plugin(&mut self, name: &str) -> bool {
        let plugins = self.plugins.get_mut();
        let len_before = plugins.len();
        plugins.retain(|slot| slot.name != name);
        plugins.len() < len_before
    }

    /// Get names of all loaded plugins.
    pub fn plugin_names(&self) -> Vec<String> {
        self.plugins
            .try_read()
            .map(|plugins| plugins.iter().map(|slot| slot.name.clone()).collect())
            .unwrap_or_default()
    }

    /// Instantiate all `plugins` that have the `gateway` or `rest` capability,
    /// without native access, and return an interceptor holding them.
    pub async fn from_plugins(
        plugins: Vec<(LoadedPlugin, HashMap<String, String>)>,
    ) -> DexResult<Self> {
        let interceptor = Self::new();
        interceptor.sync(plugins).await?;
        Ok(interceptor)
    }

    /// Make the running plugins match `wanted`, while traffic flows. A plugin
    /// whose component and settings are unchanged keeps running.
    pub async fn sync(
        &self,
        wanted: Vec<(LoadedPlugin, HashMap<String, String>)>,
    ) -> DexResult<()> {
        let runtime = PluginRuntime::with_options(RuntimeOptions {
            storages: self.storages.clone(),
            ..RuntimeOptions::default()
        })?;
        let running = self.plugins.read().await.clone();
        let mut next = Vec::new();

        for (plugin, settings) in wanted {
            let name = plugin.manifest.name.clone();
            let capabilities = plugin.manifest.capabilities.to_vec();
            if !capabilities.contains(&Capability::Gateway)
                && !capabilities.contains(&Capability::Rest)
                && !capabilities.contains(&Capability::Ui)
            {
                debug!(plugin = %name, "Skipping plugin without gateway/rest/ui capability");
                continue;
            }
            // Proxy mode has no native capabilities.
            let set: CapabilitySet = capabilities.iter().copied().collect();
            if let Err(e) = set.check_availability(false) {
                warn!(plugin = %name, "Plugin requires native layer, skipping: {}", e);
                continue;
            }

            let reads_gateway = capabilities.contains(&Capability::Gateway);
            let reads_rest = capabilities.contains(&Capability::Rest);
            let origin = Origin {
                wasm: plugin.code.clone(),
                settings: settings.clone(),
                capabilities,
                entry: plugin.manifest.entry.clone(),
            };
            let unchanged = running
                .iter()
                .find(|slot| slot.name == name && slot.origin.as_deref() == Some(&origin));
            if let Some(slot) = unchanged {
                next.push(slot.clone());
                continue;
            }
            match runtime.instantiate_with_settings(&plugin, settings).await {
                Ok(instance) => {
                    debug!(plugin = %name, "Plugin instantiated for proxy interception");
                    next.push(Slot {
                        scene: instance.scene(),
                        instance: Arc::new(Mutex::new(instance)),
                        reads_gateway,
                        reads_rest,
                        name,
                        origin: Some(Arc::new(origin)),
                    });
                }
                // A bad plugin shouldn't break the proxy, nor a bad update
                // stop the version that was running.
                Err(e) => {
                    error!(plugin = %name, "Failed to instantiate plugin: {}", e);
                    next.extend(running.iter().find(|slot| slot.name == name).cloned());
                }
            }
        }

        *self.plugins.write().await = next;
        Ok(())
    }

    /// The panels the running plugins want on screen.
    pub async fn scenes(&self) -> Vec<PluginScene> {
        let plugins = self.plugins.read().await;
        plugins
            .iter()
            .map(|slot| {
                let scene = slot.scene.get();
                PluginScene {
                    plugin: slot.name.clone(),
                    panels: scene.panels,
                    styles: scene.styles,
                    slots: scene.slots,
                    menu: scene.menu,
                }
            })
            .filter(|scene| {
                !scene.panels.is_empty()
                    || !scene.styles.is_empty()
                    || scene.slots.iter().any(|slot| !slot.items.is_empty())
                    || scene.menu.is_some()
            })
            .collect()
    }

    /// Tell a plugin that one of its buttons was pressed.
    pub async fn ui_event(&self, event: &UiEvent) {
        let instance = {
            let plugins = self.plugins.read().await;
            let slot = plugins.iter().find(|slot| slot.name == event.plugin);
            slot.map(|slot| slot.instance.clone())
        };
        let Some(instance) = instance else {
            return;
        };
        let json = serde_json::json!({ "panel": event.panel, "button": event.button });
        let mut plugin = instance.lock().await;
        if plugin.has_export(UI_EVENT_EXPORT) {
            if let Err(e) = plugin.on_ui_event(&json.to_string()).await {
                warn!(plugin = %event.plugin, "UI event failed: {}", e);
            }
        }
    }

    /// The running plugins that `may` see a kind of traffic.
    async fn instances(&self, may: fn(&Slot) -> bool) -> Vec<Arc<Mutex<PluginInstance>>> {
        let plugins = self.plugins.read().await;
        let allowed = plugins.iter().filter(|slot| may(slot));
        allowed.map(|slot| slot.instance.clone()).collect()
    }
}

impl Default for PluginProxyInterceptor {
    fn default() -> Self {
        Self::new()
    }
}

impl ProxyInterceptor for PluginProxyInterceptor {
    fn reads_server_messages(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let plugins = self.plugins.read().await;
            plugins.iter().any(|slot| slot.reads_gateway)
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
                if plugin_view::carries_token(msg.direction, text) {
                    return InterceptAction::Modify(current_frame);
                }
            }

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

            InterceptAction::Modify(current_frame)
        })
    }

    fn on_rest_request(&self, req: RestRequest) -> BoxFuture<'_, RestRequestAction> {
        Box::pin(async move {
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
                    let verdict = plugin
                        .on_message_send(&draft.channel_id, draft.editing, &draft.content)
                        .await;
                    match verdict {
                        Ok(SendVerdict::Unchanged) => {}
                        Ok(SendVerdict::Changed(content)) => {
                            draft.write(&mut current_req, content);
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
