//! Discord Gateway WebSocket MITM proxy and frame interception.

use crate::compressed::{relay, ServerStream};
use crate::full_state::{self, Outbound};
use crate::intercept::{
    FullState, GatewayDirection, GatewayMessage, InterceptAction, NoopInterceptor,
    ProxyInterceptor, UpstreamClient,
};
use crate::plugin_view;
use dexcore::{DexError, DexResult};
use futures_util::{SinkExt, StreamExt};
use http::{HeaderMap, HeaderName, HeaderValue};
use rustls::pki_types::ServerName;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, info, warn};

/// How often a connection whose stream is not unpacked is checked for a plugin
/// that now wants it.
const READER_CHECK: Duration = Duration::from_secs(1);
/// How often to look for something to send of our own.
const OWN_CHECK: Duration = Duration::from_secs(1);
/// How long after the client signed in that may start: Discord closes a
/// connection that sends anything before it is.
const SIGNED_IN: Duration = Duration::from_secs(5);
/// Discord's close code for "unknown error": the client connects again.
const CONNECT_AGAIN: u16 = 4000;

/// Handle an incoming Gateway WebSocket connection over MITM TLS.
pub async fn handle_gateway_connection<S>(
    stream: S,
    default_host: String,
    default_port: u16,
    upstream: UpstreamClient,
    interceptor: Arc<dyn ProxyInterceptor>,
) -> DexResult<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut captured_uri = "/".to_string();
    let mut captured_host: Option<String> = None;
    let mut captured_headers = HeaderMap::new();
    let mut captured_protocol: Option<String> = None;

    let client_ws =
        tokio_tungstenite::accept_hdr_async(stream, |req: &Request, mut resp: Response| {
            captured_uri = req.uri().to_string();
            if let Some(host_val) = req.headers().get(http::header::HOST) {
                if let Ok(s) = host_val.to_str() {
                    captured_host = Some(s.to_string());
                }
            }
            for (name, value) in req.headers() {
                let lower = name.as_str().to_ascii_lowercase();
                if matches!(lower.as_str(), "user-agent" | "origin" | "accept-language") {
                    captured_headers.insert(name.clone(), value.clone());
                }
            }
            if let Some(proto) = req.headers().get("sec-websocket-protocol") {
                if let Ok(proto_str) = proto.to_str() {
                    if let Some(first) = proto_str
                        .split(',')
                        .next()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        captured_protocol = Some(first.to_string());
                        if let Ok(hv) = HeaderValue::from_str(first) {
                            resp.headers_mut().insert("sec-websocket-protocol", hv);
                        }
                    }
                }
            }
            Ok(resp)
        })
        .await
        .map_err(|e| DexError::proxy(format!("Downstream WebSocket handshake failed: {e}")))?;

    let authority = captured_host.unwrap_or_else(|| {
        if default_port == 443 {
            default_host.clone()
        } else {
            format!("{default_host}:{default_port}")
        }
    });
    let (host, port) = split_host_port(&authority, default_port);
    // Voice and sign-in sockets on Discord's other hosts carry keys and tokens.
    let interceptor = if is_main_gateway(&host) {
        interceptor
    } else {
        Arc::new(NoopInterceptor)
    };

    let target_socket = upstream.target_socket(&host, port);
    let tcp_stream = TcpStream::connect(&target_socket)
        .await
        .map_err(|e| DexError::proxy(format!("Upstream Gateway TCP connect failed: {e}")))?;

    let server_name = ServerName::try_from(host.clone())
        .map_err(|e| DexError::proxy(format!("Invalid Gateway server name '{host}': {e}")))?;
    let tls_connector = TlsConnector::from(Arc::clone(&upstream.tls_config));
    let upstream_tls = tls_connector
        .connect(server_name, tcp_stream)
        .await
        .map_err(|e| DexError::proxy(format!("Upstream Gateway TLS handshake failed: {e}")))?;

    let ws_url = format!("wss://{authority}{captured_uri}");
    let mut req_builder = http::Request::builder()
        .method("GET")
        .uri(&ws_url)
        .header("Host", &authority)
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", generate_key());

    if let Some(proto) = &captured_protocol {
        req_builder = req_builder.header("Sec-WebSocket-Protocol", proto);
    }

    let mut ws_request = req_builder
        .body(())
        .map_err(|e| DexError::proxy(format!("Failed to build upstream WS request: {e}")))?;

    for (name, value) in &captured_headers {
        if let Ok(cloned_name) = HeaderName::from_bytes(name.as_str().as_bytes()) {
            ws_request.headers_mut().insert(cloned_name, value.clone());
        }
    }

    let (upstream_ws, _resp) = tokio_tungstenite::client_async(ws_request, upstream_tls)
        .await
        .map_err(|e| DexError::proxy(format!("Upstream WebSocket handshake failed: {e}")))?;

    let sanitized_path = captured_uri.split('?').next().unwrap_or("/");
    info!(host = %host, path = %sanitized_path, "Gateway WebSocket tunnel established");

    // Fixed for the life of the connection: the stream cannot be taken over,
    // or given back, half way.
    let mut compressed = if interceptor.reads_server_messages().await {
        ServerStream::for_uri(&captured_uri)?
    } else {
        None
    };
    // So a plugin switched on later, which would see nothing of a stream left
    // packed, needs a new connection.
    let left_packed = compressed.is_none() && ServerStream::for_uri(&captured_uri)?.is_some();
    let mut reader_check = tokio::time::interval(READER_CHECK);
    let mut own_check = tokio::time::interval(OWN_CHECK);
    let mut signed_in: Option<tokio::time::Instant> = None;

    let (mut client_tx, mut client_rx) = client_ws.split();
    let (mut upstream_tx, mut upstream_rx) = upstream_ws.split();

    loop {
        tokio::select! {
            _ = reader_check.tick(), if left_packed => {
                if interceptor.reads_server_messages().await {
                    info!("A plugin reads messages now: closing the Gateway connection for the client to resume");
                    let _ = client_tx.send(connect_again()).await;
                    // Upstream is dropped with no close frame, which would end
                    // the session the client is to resume.
                    break;
                }
            }
            _ = own_check.tick(), if signed_in.is_some() => {
                if signed_in.is_some_and(|at| at.elapsed() < SIGNED_IN) {
                    continue;
                }
                let state = interceptor.full_state().await;
                if compressed.is_some() && matches!(state, FullState::Unasked | FullState::Renew) {
                    info!("What plugins ask for changed: closing the Gateway connection for a new session");
                    let _ = client_tx.send(connect_again()).await;
                    break;
                }
                if let Some(own) = interceptor.due_client_message().await {
                    debug!("Sending a presence that plugins changed");
                    if let Err(e) = upstream_tx.send(own).await {
                        warn!("Failed sending to upstream Gateway: {e}");
                        break;
                    }
                }
            }
            next_client = client_rx.next() => {
                match next_client {
                    Some(Ok(msg)) => {
                        if let Message::Close(frame) = msg {
                            let _ = upstream_tx.send(Message::Close(frame)).await;
                            break;
                        }
                        log_frame_metadata(GatewayDirection::ClientToServer, &msg);
                        // Only on a stream that can be read: on another, a
                        // new session would tell the plugins nothing.
                        let outbound = if compressed.is_some() {
                            full_state::outbound(msg, interceptor.as_ref()).await
                        } else {
                            Outbound::Send(msg)
                        };
                        let msg = match outbound {
                            Outbound::Send(msg) => msg,
                            Outbound::Answer(answer) => {
                                let Some(stream) = compressed.as_mut() else {
                                    continue;
                                };
                                let sent = match stream.pack(answer) {
                                    Ok(packed) => client_tx.send(Message::Binary(packed)).await,
                                    Err(e) => {
                                        warn!("{e}");
                                        break;
                                    }
                                };
                                if let Err(e) = sent {
                                    warn!("Failed forwarding frame to downstream client: {e}");
                                    break;
                                }
                                continue;
                            }
                        };
                        if let Message::Text(text) = &msg {
                            if plugin_view::carries_token(GatewayDirection::ClientToServer, text) {
                                signed_in = Some(tokio::time::Instant::now());
                            }
                        }
                        let action = interceptor
                            .on_gateway_message(GatewayMessage {
                                direction: GatewayDirection::ClientToServer,
                                frame: msg.clone(),
                            })
                            .await;
                        match action {
                            InterceptAction::Pass => {
                                if let Err(e) = upstream_tx.send(msg).await {
                                    warn!("Failed forwarding frame to upstream Gateway: {e}");
                                    break;
                                }
                            }
                            InterceptAction::Modify(modified) => {
                                if let Err(e) = upstream_tx.send(modified).await {
                                    warn!("Failed forwarding modified frame to upstream Gateway: {e}");
                                    break;
                                }
                            }
                            InterceptAction::Suppress => {
                                debug!("Suppressed client-to-server Gateway frame");
                            }
                        }
                    }
                    Some(Err(e)) => {
                        debug!("Client Gateway WebSocket read ended: {e}");
                        let _ = upstream_tx.close().await;
                        break;
                    }
                    None => {
                        let _ = upstream_tx.close().await;
                        break;
                    }
                }
            }
            next_upstream = upstream_rx.next() => {
                match next_upstream {
                    Some(Ok(msg)) => {
                        if let Message::Close(frame) = msg {
                            let _ = client_tx.send(Message::Close(frame)).await;
                            break;
                        }
                        log_frame_metadata(GatewayDirection::ServerToClient, &msg);
                        if let (Some(stream), Message::Binary(frame)) = (compressed.as_mut(), &msg) {
                            match relay(stream, frame, interceptor.as_ref()).await {
                                Ok(Some(packed)) => {
                                    if let Err(e) = client_tx.send(Message::Binary(packed)).await {
                                        warn!("Failed forwarding frame to downstream client: {e}");
                                        break;
                                    }
                                }
                                Ok(None) => {}
                                // The stream is lost; the client connects anew.
                                Err(e) => {
                                    warn!("{e}");
                                    let _ = client_tx.close().await;
                                    break;
                                }
                            }
                            continue;
                        }
                        let action = interceptor
                            .on_gateway_message(GatewayMessage {
                                direction: GatewayDirection::ServerToClient,
                                frame: msg.clone(),
                            })
                            .await;
                        let action = as_shown(interceptor.as_ref(), &msg, action).await;
                        match action {
                            InterceptAction::Pass => {
                                if let Err(e) = client_tx.send(msg).await {
                                    warn!("Failed forwarding frame to downstream client: {e}");
                                    break;
                                }
                            }
                            InterceptAction::Modify(modified) => {
                                if let Err(e) = client_tx.send(modified).await {
                                    warn!("Failed forwarding modified frame to downstream client: {e}");
                                    break;
                                }
                            }
                            InterceptAction::Suppress => {
                                debug!("Suppressed server-to-client Gateway frame");
                            }
                        }
                    }
                    Some(Err(e)) => {
                        debug!("Upstream Gateway WebSocket read ended: {e}");
                        let _ = client_tx.close().await;
                        break;
                    }
                    None => {
                        let _ = client_tx.close().await;
                        break;
                    }
                }
            }
        }
    }

    Ok(())
}

/// `action` on the server's `frame`, with what the client is to be given of it
/// having had a last look.
async fn as_shown(
    interceptor: &dyn ProxyInterceptor,
    frame: &Message,
    action: InterceptAction<Message>,
) -> InterceptAction<Message> {
    let given = match &action {
        InterceptAction::Pass => Some(frame),
        InterceptAction::Modify(changed) => Some(changed),
        InterceptAction::Suppress => None,
    };
    let changed = match given {
        Some(Message::Text(text)) => interceptor.view_server_message(text).await,
        _ => None,
    };
    changed.map_or(action, |text| InterceptAction::Modify(Message::Text(text)))
}

/// Have the client connect again, and resume.
fn connect_again() -> Message {
    Message::Close(Some(CloseFrame {
        code: CONNECT_AGAIN.into(),
        reason: "".into(),
    }))
}

fn is_main_gateway(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host.starts_with("gateway") && host.ends_with(".discord.gg")
}

fn split_host_port(authority: &str, default_port: u16) -> (String, u16) {
    if let Some((host, port_str)) = authority.rsplit_once(':') {
        if !host.contains(']') || authority.starts_with('[') && host.ends_with(']') {
            if let Ok(port) = port_str.parse::<u16>() {
                let clean = host.trim_start_matches('[').trim_end_matches(']');
                return (clean.to_string(), port);
            }
        }
    }
    (authority.to_string(), default_port)
}

/// Log only non-sensitive frame metadata (opcode/event name/size; never tokens or message content).
pub(crate) fn log_frame_metadata(direction: GatewayDirection, msg: &Message) {
    let dir = match direction {
        GatewayDirection::ClientToServer => "c2s",
        GatewayDirection::ServerToClient => "s2c",
    };

    match msg {
        Message::Text(text) => {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(text) {
                let op = val.get("op").and_then(|v| v.as_u64());
                let event = val.get("t").and_then(|v| v.as_str()).unwrap_or("-");
                debug!(direction = dir, kind = "text", op = ?op, event = %event, bytes = text.len(), "Gateway frame");
            } else {
                debug!(
                    direction = dir,
                    kind = "text",
                    bytes = text.len(),
                    "Gateway frame"
                );
            }
        }
        Message::Binary(bin) => {
            debug!(
                direction = dir,
                kind = "binary",
                bytes = bin.len(),
                "Gateway frame"
            );
        }
        Message::Ping(p) => {
            debug!(
                direction = dir,
                kind = "ping",
                bytes = p.len(),
                "Gateway frame"
            );
        }
        Message::Pong(p) => {
            debug!(
                direction = dir,
                kind = "pong",
                bytes = p.len(),
                "Gateway frame"
            );
        }
        Message::Close(_) | Message::Frame(_) => {}
    }
}
