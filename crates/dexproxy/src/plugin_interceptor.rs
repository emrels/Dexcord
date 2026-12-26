//! Plugin proxy interceptor that bridges proxy hooks to WASM plugin exports.

use crate::intercept::{
    BoxFuture, GatewayDirection, GatewayMessage, InterceptAction, ProxyInterceptor, RestRequest,
    RestRequestAction, RestResponse, RestResponseAction,
};
use base64::Engine as _;
use dexcore::scene::{PluginScene, UiEvent};
use dexcore::DexResult;
use dexplugin::capability::{Capability, CapabilitySet};
use dexplugin::manifest::LoadedPlugin;
use dexplugin::runtime::{
    PluginInstance, PluginRuntime, RuntimeOptions, SharedScene, UI_EVENT_EXPORT,
};
use http::HeaderMap;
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
}

/// One running plugin.
#[derive(Clone)]
struct Slot {
    instance: Arc<Mutex<PluginInstance>>,
    name: String,
    scene: SharedScene,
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
        }
    }

    /// Add a plugin instance to the interceptor.
    pub fn add_plugin(&mut self, instance: PluginInstance) {
        let slot = Slot {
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
        let runtime = PluginRuntime::with_options(RuntimeOptions::default())?;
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

            let origin = Origin {
                wasm: plugin.wasm_bytes.clone(),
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
            .map(|slot| PluginScene {
                plugin: slot.name.clone(),
                panels: slot.scene.get().panels,
            })
            .filter(|scene| !scene.panels.is_empty())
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

    async fn instances(&self) -> Vec<Arc<Mutex<PluginInstance>>> {
        let plugins = self.plugins.read().await;
        plugins.iter().map(|slot| slot.instance.clone()).collect()
    }
}

impl Default for PluginProxyInterceptor {
    fn default() -> Self {
        Self::new()
    }
}

impl ProxyInterceptor for PluginProxyInterceptor {
    fn on_gateway_message(
        &self,
        msg: GatewayMessage,
    ) -> BoxFuture<'_, InterceptAction<tokio_tungstenite::tungstenite::Message>> {
        Box::pin(async move {
            let mut current_frame = msg.frame;
            let plugins = self.instances().await;

            // Close/frame messages bypass plugin interception.
            if matches!(
                current_frame,
                tokio_tungstenite::tungstenite::Message::Close(_)
                    | tokio_tungstenite::tungstenite::Message::Frame(_)
            ) {
                return InterceptAction::Modify(current_frame);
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
                    tokio_tungstenite::tungstenite::Message::Binary(bin) => {
                        // Encode binary as base64 for JSON transport
                        base64::engine::general_purpose::STANDARD.encode(bin)
                    }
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
                            tokio_tungstenite::tungstenite::Message::Binary(_) => {
                                match base64::engine::general_purpose::STANDARD.decode(result) {
                                    Ok(bytes) => {
                                        current_frame =
                                            tokio_tungstenite::tungstenite::Message::Binary(bytes);
                                    }
                                    Err(e) => {
                                        error!(
                                            plugin = %plugin.manifest_name(),
                                            "Plugin returned invalid base64 for binary Gateway frame: {e}"
                                        );
                                    }
                                }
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
                            tokio_tungstenite::tungstenite::Message::Close(_)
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
            let mut current_req = req;
            let plugins = self.instances().await;

            for plugin_lock in plugins {
                let mut plugin = plugin_lock.lock().await;

                if !plugin.has_export(dexplugin::runtime::REST_REQUEST_EXPORT) {
                    continue;
                }

                // Serialize request to JSON
                let request_json = match serialize_rest_request(&current_req) {
                    Ok(json) => json,
                    Err(e) => {
                        error!(
                            plugin = %plugin.manifest_name(),
                            "Failed to serialize REST request: {}", e
                        );
                        continue;
                    }
                };

                match plugin.on_rest_request(&request_json).await {
                    Ok(result) => {
                        if result.is_empty() {
                            // Empty means no change
                            continue;
                        }

                        // Try to parse modified request
                        match deserialize_rest_request(&result) {
                            Ok(modified) => {
                                current_req = modified;
                            }
                            Err(e) => {
                                error!(
                                    plugin = %plugin.manifest_name(),
                                    "Failed to parse modified REST request: {}", e
                                );
                            }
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
        _req: &'a RestRequest,
        resp: RestResponse,
    ) -> BoxFuture<'a, RestResponseAction> {
        Box::pin(async move {
            let mut current_resp = resp;
            let plugins = self.instances().await;

            for plugin_lock in plugins {
                let mut plugin = plugin_lock.lock().await;

                if !plugin.has_export(dexplugin::runtime::REST_RESPONSE_EXPORT) {
                    continue;
                }

                // Serialize response to JSON
                let response_json = match serialize_rest_response(&current_resp) {
                    Ok(json) => json,
                    Err(e) => {
                        error!(
                            plugin = %plugin.manifest_name(),
                            "Failed to serialize REST response: {}", e
                        );
                        continue;
                    }
                };

                match plugin.on_rest_response(&response_json).await {
                    Ok(result) => {
                        if result.is_empty() {
                            // Empty means no change
                            continue;
                        }

                        // Try to parse modified response
                        match deserialize_rest_response(&result) {
                            Ok(modified) => {
                                current_resp = modified;
                            }
                            Err(e) => {
                                error!(
                                    plugin = %plugin.manifest_name(),
                                    "Failed to parse modified REST response: {}", e
                                );
                            }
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

/// Serialize a RestRequest to JSON string.
fn serialize_rest_request(req: &RestRequest) -> DexResult<String> {
    let headers: std::collections::HashMap<String, String> = req
        .headers
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.to_string(), s.to_string())))
        .collect();

    let body_b64 = base64::engine::general_purpose::STANDARD.encode(&req.body);

    let json = serde_json::json!({
        "method": req.method,
        "uri": req.uri,
        "host": req.host,
        "headers": headers,
        "body": body_b64,
    });

    Ok(json.to_string())
}

/// Deserialize a RestRequest from JSON string.
fn deserialize_rest_request(json: &str) -> DexResult<RestRequest> {
    #[derive(serde::Deserialize)]
    struct RestRequestData {
        method: String,
        uri: String,
        host: String,
        headers: std::collections::HashMap<String, String>,
        body: String,
    }

    let data: RestRequestData = serde_json::from_str(json)?;

    let mut headers = HeaderMap::new();
    for (k, v) in data.headers {
        if let (Ok(name), Ok(value)) = (
            http::HeaderName::from_bytes(k.as_bytes()),
            http::HeaderValue::from_str(&v),
        ) {
            headers.append(name, value);
        }
    }

    let body = base64::engine::general_purpose::STANDARD
        .decode(&data.body)
        .map_err(|e| dexcore::DexError::plugin(format!("Base64 decode error: {}", e)))?;

    Ok(RestRequest {
        method: data.method,
        uri: data.uri,
        host: data.host,
        headers,
        body,
    })
}

/// Serialize a RestResponse to JSON string.
fn serialize_rest_response(resp: &RestResponse) -> DexResult<String> {
    let headers: std::collections::HashMap<String, String> = resp
        .headers
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.to_string(), s.to_string())))
        .collect();

    let body_b64 = base64::engine::general_purpose::STANDARD.encode(&resp.body);

    let json = serde_json::json!({
        "status": resp.status,
        "reason": resp.reason,
        "headers": headers,
        "body": body_b64,
    });

    Ok(json.to_string())
}

/// Deserialize a RestResponse from JSON string.
fn deserialize_rest_response(json: &str) -> DexResult<RestResponse> {
    #[derive(serde::Deserialize)]
    struct RestResponseData {
        status: u16,
        reason: String,
        headers: std::collections::HashMap<String, String>,
        body: String,
    }

    let data: RestResponseData = serde_json::from_str(json)?;

    let mut headers = HeaderMap::new();
    for (k, v) in data.headers {
        if let (Ok(name), Ok(value)) = (
            http::HeaderName::from_bytes(k.as_bytes()),
            http::HeaderValue::from_str(&v),
        ) {
            headers.append(name, value);
        }
    }

    let body = base64::engine::general_purpose::STANDARD
        .decode(&data.body)
        .map_err(|e| dexcore::DexError::plugin(format!("Base64 decode error: {}", e)))?;

    Ok(RestResponse {
        status: data.status,
        reason: data.reason,
        headers,
        body,
    })
}
