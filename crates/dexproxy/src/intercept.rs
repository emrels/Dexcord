//! Interception hooks and upstream TLS configuration for Gateway and REST traffic.

use dexcore::{DexError, DexResult};
use http::HeaderMap;
use rustls::pki_types::CertificateDer;
use rustls::{ClientConfig, RootCertStore};
use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use tokio_tungstenite::tungstenite::Message;

#[allow(deprecated)]
use rustls::crypto::ring::default_provider as ring_default_provider;

/// Boxed future alias used by async proxy interceptor hooks.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Action returned by Gateway interception hooks.
#[derive(Debug, Clone)]
pub enum InterceptAction<T> {
    /// Forward the payload unchanged.
    Pass,
    /// Replace the payload with a modified value.
    Modify(T),
    /// Drop the payload so it is not forwarded.
    Suppress,
}

/// Direction of a Gateway WebSocket frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayDirection {
    /// Sent by Discord client toward Discord Gateway.
    ClientToServer,
    /// Sent by Discord Gateway toward Discord client.
    ServerToClient,
}

/// Gateway WebSocket message passed to interception hooks.
#[derive(Debug, Clone)]
pub struct GatewayMessage {
    /// Traffic direction.
    pub direction: GatewayDirection,
    /// WebSocket frame payload.
    pub frame: Message,
}

/// Parsed HTTP REST request intercepted by the proxy.
#[derive(Debug, Clone)]
pub struct RestRequest {
    /// HTTP method (GET, POST, PATCH, etc.).
    pub method: String,
    /// Request path and query string (e.g. `/api/v9/users/@me`).
    pub uri: String,
    /// Target host header value (without port if default 443).
    pub host: String,
    /// Request headers.
    pub headers: HeaderMap,
    /// Request body bytes.
    pub body: Vec<u8>,
}

/// Parsed HTTP REST response returned from upstream or synthesized by a hook.
#[derive(Debug, Clone)]
pub struct RestResponse {
    /// HTTP status code.
    pub status: u16,
    /// Reason phrase (e.g. `OK`).
    pub reason: String,
    /// Response headers.
    pub headers: HeaderMap,
    /// Response body bytes.
    pub body: Vec<u8>,
}

/// Decision returned by `on_rest_request`.
#[derive(Debug, Clone)]
pub enum RestRequestAction {
    /// Forward the request as-is.
    Pass,
    /// Forward a modified request.
    Modify(RestRequest),
    /// Short-circuit upstream and return a synthetic response directly to the client.
    Respond(RestResponse),
}

/// Decision returned by `on_rest_response`.
#[derive(Debug, Clone)]
pub enum RestResponseAction {
    /// Forward the upstream response as-is.
    Pass,
    /// Forward a modified response.
    Modify(RestResponse),
    /// Suppress the upstream response (returns `204 No Content`).
    Suppress,
}

/// Whether sign-ins are to ask the server for everything it would tell a
/// client that has nothing cached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullState {
    NotWanted,
    /// Wanted, and no session has been asked for it yet.
    Unasked,
    Asked,
    /// A new session is wanted, signed in as the client would: what it is
    /// given changed, not what it is to be told.
    Renew,
}

/// Hook interface for observing, modifying, or suppressing Gateway and REST traffic.
pub trait ProxyInterceptor: Send + Sync {
    /// Intercept a Gateway WebSocket frame in either direction.
    fn on_gateway_message(&self, _msg: GatewayMessage) -> BoxFuture<'_, InterceptAction<Message>> {
        Box::pin(async { InterceptAction::Pass })
    }

    /// Whether this wants the messages the server sends. Its compressed stream
    /// is then unpacked, and message events are shown as text frames.
    fn reads_server_messages(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }

    /// A message of the main Gateway, as the server sent it, before anything
    /// else is done with it.
    fn observe_server_message<'a>(&'a self, _text: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    /// A message of the server as the client is to be given it, last of all:
    /// `None` where it stays as it is. The client alone sees the answer.
    fn view_server_message<'a>(&'a self, _text: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    fn full_state(&self) -> BoxFuture<'_, FullState> {
        Box::pin(async { FullState::NotWanted })
    }

    /// A session is being signed in for it.
    fn asked_full_state(&self) {}

    /// A message to send to Discord's Gateway now as if the client had. It is
    /// asked for about once a second while a session is signed in.
    fn due_client_message(&self) -> BoxFuture<'_, Option<Message>> {
        Box::pin(async { None })
    }

    /// Intercept an outgoing REST HTTPS request before it is sent upstream.
    fn on_rest_request(&self, _req: RestRequest) -> BoxFuture<'_, RestRequestAction> {
        Box::pin(async { RestRequestAction::Pass })
    }

    /// Intercept an incoming REST HTTPS response before it is written to the client.
    fn on_rest_response<'a>(
        &'a self,
        _req: &'a RestRequest,
        _resp: RestResponse,
    ) -> BoxFuture<'a, RestResponseAction> {
        Box::pin(async { RestResponseAction::Pass })
    }
}

/// Default no-op interceptor that forwards all traffic untouched.
#[derive(Debug, Default)]
pub struct NoopInterceptor;

impl ProxyInterceptor for NoopInterceptor {}

/// Shared upstream TLS client configuration and optional host/socket overrides (used in tests).
#[derive(Clone)]
pub struct UpstreamClient {
    /// TLS client configuration for upstream WebSocket connections.
    pub tls_config: Arc<ClientConfig>,
    /// HTTP client for upstream REST requests.
    pub http_client: reqwest::Client,
    /// Optional host-to-socket overrides (e.g. routing `discord.com:443` to a local mock server).
    pub host_overrides: Arc<HashMap<String, SocketAddr>>,
}

impl UpstreamClient {
    /// Create an upstream client trusting system/webpki roots plus any extra DER certificates.
    pub fn new(
        extra_root_certs: &[CertificateDer<'static>],
        host_overrides: HashMap<String, SocketAddr>,
    ) -> DexResult<Self> {
        let mut root_store = RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

        if let Ok(native_certs) = rustls_native_certs::load_native_certs() {
            for cert in native_certs {
                let _ = root_store.add(cert);
            }
        }

        let mut reqwest_builder = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .use_rustls_tls();

        for cert in extra_root_certs {
            root_store
                .add(cert.clone())
                .map_err(|e| DexError::proxy(format!("Invalid extra root cert: {e}")))?;
            let reqwest_cert = reqwest::Certificate::from_der(cert.as_ref())
                .map_err(|e| DexError::proxy(format!("Invalid reqwest root cert: {e}")))?;
            reqwest_builder = reqwest_builder.add_root_certificate(reqwest_cert);
        }

        for (authority, addr) in &host_overrides {
            let host = authority
                .split(':')
                .next()
                .unwrap_or(authority)
                .to_ascii_lowercase();
            reqwest_builder = reqwest_builder.resolve(&host, *addr);
        }

        #[allow(deprecated)]
        let provider = Arc::new(ring_default_provider());
        let tls_config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
            .map_err(DexError::Tls)?
            .with_root_certificates(root_store)
            .with_no_client_auth();

        let http_client = reqwest_builder
            .build()
            .map_err(|e| DexError::proxy(format!("Failed to build upstream HTTP client: {e}")))?;

        Ok(Self {
            tls_config: Arc::new(tls_config),
            http_client,
            host_overrides: Arc::new(host_overrides),
        })
    }

    /// Resolve the TCP socket address string or override for `host` and `port`.
    pub fn target_socket(&self, host: &str, port: u16) -> String {
        let key_with_port = format!("{}:{}", host.to_ascii_lowercase(), port);
        if let Some(addr) = self.host_overrides.get(&key_with_port) {
            return addr.to_string();
        }
        if let Some(addr) = self.host_overrides.get(&host.to_ascii_lowercase()) {
            return addr.to_string();
        }
        format!("{host}:{port}")
    }
}
