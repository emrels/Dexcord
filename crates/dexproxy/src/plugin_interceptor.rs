//! Plugin proxy interceptor that bridges proxy hooks to WASM plugin exports.

use crate::intercept::{
    BoxFuture, GatewayDirection, GatewayMessage, InterceptAction, ProxyInterceptor, RestRequest,
    RestRequestAction, RestResponse, RestResponseAction,
};
use base64::Engine as _;
use dexcore::DexResult;
use dexplugin::manifest::LoadedPlugin;
use dexplugin::runtime::{PluginInstance, PluginRuntime, RuntimeOptions};
use http::HeaderMap;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, error, warn};

/// Bridge between the proxy layer and the plugin runtime.
///
/// Holds instantiated plugins and forwards interception events to their
/// exported functions (`on-gateway-message`, `on-rest-request`, `on-rest-response`).
pub struct PluginProxyInterceptor {
    /// Running plugin instances that have the `gateway` or `rest` capability.
    plugins: Vec<Arc<RwLock<PluginInstance>>>,
}

impl PluginProxyInterceptor {
    /// Create a new interceptor with no plugins.
    pub fn new() -> Self {
        Self {
            plugins: Vec::new(),
        }
    }

    /// Add a plugin instance to the interceptor (hot-reload).
    pub fn add_plugin(&mut self, instance: PluginInstance) {
        self.plugins.push(Arc::new(RwLock::new(instance)));
    }

    /// Remove a plugin by manifest name (hot-reload).
    pub fn remove_plugin(&mut self, name: &str) -> bool {
        let len_before = self.plugins.len();
        self.plugins.retain(|p| {
            // We need to check the manifest name - we can do this by blocking on the lock
            // Since this is a hot-reload operation, we use try_read to avoid deadlocks
            if let Ok(plugin) = p.try_read() {
                plugin.manifest_name() != name
            } else {
                // If we can't acquire the lock, keep the plugin (it's currently in use)
                true
            }
        });
        self.plugins.len() < len_before
    }

    /// Get names of all loaded plugins.
    pub fn plugin_names(&self) -> Vec<String> {
        self.plugins
            .iter()
            .filter_map(|p| {
                p.try_read()
                    .ok()
                    .map(|plugin| plugin.manifest_name().to_string())
            })
            .collect()
    }

    /// Create a runtime, instantiate all enabled plugins with proxy capabilities,
    /// and return a configured interceptor.
    ///
    /// This is a convenience function that:
    /// 1. Creates a `PluginRuntime` in proxy mode (native_enabled = false)
    /// 2. Instantiates all plugins that have `gateway` or `rest` capability
    /// 3. Returns an interceptor holding those instances
    pub async fn from_plugins(
        plugins: Vec<(LoadedPlugin, HashMap<String, String>)>,
    ) -> DexResult<Self> {
        let runtime = PluginRuntime::with_options(RuntimeOptions::default())?;
        let mut interceptor = Self::new();

        for (plugin, settings) in plugins {
            let capabilities = plugin.manifest.capabilities.to_vec();
            let has_gateway = capabilities.contains(&dexplugin::capability::Capability::Gateway);
            let has_rest = capabilities.contains(&dexplugin::capability::Capability::Rest);

            if !has_gateway && !has_rest {
                debug!(plugin = %plugin.manifest.name, "Skipping plugin without gateway/rest capability");
                continue;
            }

            // Check if plugin is compatible with proxy mode (no native capabilities)
            let cap_set: dexplugin::capability::CapabilitySet = capabilities.into_iter().collect();
            if let Err(e) = cap_set.check_availability(false) {
                warn!(plugin = %plugin.manifest.name, "Plugin requires native layer, skipping: {}", e);
                continue;
            }

            match runtime.instantiate_with_settings(&plugin, settings).await {
                Ok(instance) => {
                    debug!(plugin = %plugin.manifest.name, "Plugin instantiated for proxy interception");
                    interceptor.add_plugin(instance);
                }
                Err(e) => {
                    error!(plugin = %plugin.manifest.name, "Failed to instantiate plugin: {}", e);
                    // Continue with other plugins - a bad plugin shouldn't break the proxy
                }
            }
        }

        Ok(interceptor)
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
        // Collect all plugins that have the gateway capability
        let plugins = self.plugins.to_vec();

        Box::pin(async move {
            let mut current_frame = msg.frame;

            // Close/frame messages bypass plugin interception.
            if matches!(
                current_frame,
                tokio_tungstenite::tungstenite::Message::Close(_)
                    | tokio_tungstenite::tungstenite::Message::Frame(_)
            ) {
                return InterceptAction::Modify(current_frame);
            }

            for plugin_lock in plugins {
                let mut plugin = plugin_lock.write().await;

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
        let plugins = self.plugins.to_vec();

        Box::pin(async move {
            let mut current_req = req;

            for plugin_lock in plugins {
                let mut plugin = plugin_lock.write().await;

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
        let plugins = self.plugins.to_vec();

        Box::pin(async move {
            let mut current_resp = resp;

            for plugin_lock in plugins {
                let mut plugin = plugin_lock.write().await;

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
