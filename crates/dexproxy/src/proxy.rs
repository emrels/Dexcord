//! Proxy server implementation supporting HTTP CONNECT tunneling and MITM TLS.

use crate::ca::{init_ca, ConnectionCertResolver, HostCertResolver};
use crate::gateway::handle_gateway_connection;
use crate::intercept::{NoopInterceptor, ProxyInterceptor, UpstreamClient};
use crate::rest::handle_rest_connection;
use crate::stream::PrefixedStream;
use dexcore::{DexConfig, DexError, DexResult, ProxyConfig};
use rustls::pki_types::CertificateDer;
use rustls::ServerConfig;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, error, info, warn};

#[allow(deprecated)]
use rustls::crypto::ring::default_provider as ring_default_provider;

/// Maximum concurrent connections.
const MAX_CONNECTIONS: usize = 1000;
const MAX_CONNECT_HEAD_BYTES: usize = 16 * 1024;

/// The domains whose traffic is read, and the only ones a new certificate
/// authority may vouch for.
pub(crate) const DEFAULT_INTERCEPT_SUFFIXES: &[&str] = &[
    "discord.com",
    "discord.gg",
    "discordapp.com",
    "discord.media",
];

/// Advanced options for configuring `ProxyServer` (hooks, custom roots, host routing).
#[derive(Default)]
pub struct ProxyOptions {
    /// Custom interception hook for Gateway and REST traffic.
    pub interceptor: Option<Arc<dyn ProxyInterceptor>>,
    /// Extra root CA certificates trusted for upstream connections (useful in tests).
    pub extra_upstream_roots: Vec<CertificateDer<'static>>,
    /// Optional host/authority socket overrides (e.g. `discord.com:443 -> 127.0.0.1:port`).
    pub upstream_overrides: HashMap<String, SocketAddr>,
    /// Additional hosts or suffixes to intercept with MITM TLS (besides Discord defaults).
    pub extra_intercept_hosts: Vec<String>,
}

/// Proxy server that handles HTTP CONNECT tunneling, Gateway (WebSocket), and REST (HTTPS).
pub struct ProxyServer {
    config: ProxyConfig,
    resolver: Arc<HostCertResolver>,
    upstream: UpstreamClient,
    interceptor: Arc<dyn ProxyInterceptor>,
    extra_intercept_hosts: Vec<String>,
    semaphore: Arc<Semaphore>,
}

impl ProxyServer {
    /// Create a new proxy server with default no-op interception.
    pub async fn new(config: DexConfig) -> DexResult<Self> {
        Self::with_options(config, ProxyOptions::default()).await
    }

    /// Create a new proxy server with custom hooks, roots, or host overrides.
    pub async fn with_options(config: DexConfig, options: ProxyOptions) -> DexResult<Self> {
        let proxy_config = config.proxy.clone();
        let (ca_cert, ca_key) = init_ca(&proxy_config).await?;

        #[allow(deprecated)]
        let provider = Arc::new(ring_default_provider());
        let resolver = Arc::new(HostCertResolver::new(ca_cert, ca_key, provider));
        let upstream =
            UpstreamClient::new(&options.extra_upstream_roots, options.upstream_overrides)?;
        let interceptor = options
            .interceptor
            .unwrap_or_else(|| Arc::new(NoopInterceptor));
        let semaphore = Arc::new(Semaphore::new(MAX_CONNECTIONS));

        Ok(Self {
            config: proxy_config,
            resolver,
            upstream,
            interceptor,
            extra_intercept_hosts: options.extra_intercept_hosts,
            semaphore,
        })
    }

    /// Return the CA certificate DER bytes used by this proxy server.
    pub fn ca_cert(&self) -> &CertificateDer<'static> {
        self.resolver.ca_cert()
    }

    /// Bind the TCP listener according to `ProxyConfig`.
    pub async fn bind(&self) -> DexResult<(TcpListener, SocketAddr)> {
        let addr: SocketAddr = format!("{}:{}", self.config.bind_addr, self.config.port)
            .parse()
            .map_err(|e| DexError::proxy(format!("Invalid bind address: {e}")))?;

        let listener = TcpListener::bind(addr).await.map_err(DexError::Io)?;
        let bound_addr = listener.local_addr().map_err(DexError::Io)?;
        Ok((listener, bound_addr))
    }

    /// Run the proxy server using its configured bind address and port.
    pub async fn run(&self) -> DexResult<()> {
        let (listener, addr) = self.bind().await?;
        info!("Proxy server listening on {}", addr);
        self.serve(listener).await
    }

    /// Accept and handle connections from an already-bound `TcpListener`.
    pub async fn serve(&self, listener: TcpListener) -> DexResult<()> {
        loop {
            let permit =
                self.semaphore
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| DexError::Internal {
                        message: "Semaphore closed".to_string(),
                    })?;

            let (stream, peer_addr) = match listener.accept().await {
                Ok(conn) => conn,
                Err(e) => {
                    warn!("Failed to accept connection: {}", e);
                    continue;
                }
            };

            let resolver = Arc::clone(&self.resolver);
            let upstream = self.upstream.clone();
            let interceptor = Arc::clone(&self.interceptor);
            let extra_intercept_hosts = self.extra_intercept_hosts.clone();

            tokio::spawn(async move {
                let _permit = permit;
                if let Err(e) = Self::handle_connection(
                    stream,
                    peer_addr,
                    resolver,
                    upstream,
                    interceptor,
                    extra_intercept_hosts,
                )
                .await
                {
                    error!("Connection error from {}: {}", peer_addr, e);
                }
            });
        }
    }

    async fn handle_connection(
        mut stream: TcpStream,
        peer_addr: SocketAddr,
        resolver: Arc<HostCertResolver>,
        upstream: UpstreamClient,
        interceptor: Arc<dyn ProxyInterceptor>,
        extra_intercept_hosts: Vec<String>,
    ) -> DexResult<()> {
        let mut peek_buf = [0u8; 8];
        let peeked = stream.peek(&mut peek_buf).await.map_err(DexError::Io)?;
        if peeked == 0 {
            return Ok(());
        }

        // Direct TLS ClientHello (record type 0x16)
        if peek_buf[0] == 0x16 {
            return Self::handle_mitm_tls(
                stream,
                peer_addr,
                "discord.com".to_string(),
                443,
                resolver,
                upstream,
                interceptor,
            )
            .await;
        }

        // HTTP CONNECT tunneling
        if peek_buf[..peeked].starts_with(b"CONNECT ") {
            let (host, port, leftover) = read_connect_request(&mut stream).await?;
            debug!(peer = %peer_addr, host = %host, port = port, "HTTP CONNECT request");

            if should_intercept_host(&host, &extra_intercept_hosts) {
                stream
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await
                    .map_err(DexError::Io)?;
                stream.flush().await.map_err(DexError::Io)?;

                let prefixed = PrefixedStream::new(leftover, stream);
                return Self::handle_mitm_tls(
                    prefixed,
                    peer_addr,
                    host,
                    port,
                    resolver,
                    upstream,
                    interceptor,
                )
                .await;
            }

            // Passthrough TCP tunnel for non-Discord hosts
            let target_socket = upstream.target_socket(&host, port);
            let mut upstream_tcp = match TcpStream::connect(&target_socket).await {
                Ok(s) => s,
                Err(e) => {
                    let _ = stream
                        .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                        .await;
                    return Err(DexError::proxy(format!(
                        "Passthrough CONNECT to {target_socket} failed: {e}"
                    )));
                }
            };

            stream
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .map_err(DexError::Io)?;
            stream.flush().await.map_err(DexError::Io)?;

            if !leftover.is_empty() {
                upstream_tcp
                    .write_all(&leftover)
                    .await
                    .map_err(DexError::Io)?;
            }
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut upstream_tcp).await;
            return Ok(());
        }

        let _ = stream
            .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n")
            .await;
        Ok(())
    }

    async fn handle_mitm_tls<S>(
        stream: S,
        peer_addr: SocketAddr,
        host: String,
        port: u16,
        resolver: Arc<HostCertResolver>,
        upstream: UpstreamClient,
        interceptor: Arc<dyn ProxyInterceptor>,
    ) -> DexResult<()>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        #[allow(deprecated)]
        let provider = Arc::new(ring_default_provider());
        let conn_resolver = Arc::new(ConnectionCertResolver::new(resolver, host.clone()));

        let mut tls_config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
            .map_err(DexError::Tls)?
            .with_no_client_auth()
            .with_cert_resolver(conn_resolver);
        tls_config.alpn_protocols = vec![b"http/1.1".to_vec()];

        let acceptor = TlsAcceptor::from(Arc::new(tls_config));
        let mut tls_stream = acceptor.accept(stream).await.map_err(DexError::Io)?;

        let mut buf = vec![0u8; 2048];
        let n = tls_stream.read(&mut buf).await.map_err(DexError::Io)?;
        if n == 0 {
            return Ok(());
        }
        buf.truncate(n);

        let preview = String::from_utf8_lossy(&buf);
        let is_websocket = preview
            .lines()
            .any(|line| line.to_ascii_lowercase().contains("upgrade: websocket"));

        let prefixed = PrefixedStream::new(buf, tls_stream);

        if is_websocket {
            info!(peer = %peer_addr, host = %host, "Gateway connection");
            handle_gateway_connection(prefixed, host, port, upstream, interceptor).await
        } else {
            debug!(peer = %peer_addr, host = %host, "REST connection");
            handle_rest_connection(prefixed, host, port, upstream, interceptor).await
        }
    }
}

async fn read_connect_request(stream: &mut TcpStream) -> DexResult<(String, u16, Vec<u8>)> {
    let mut buf = Vec::with_capacity(1024);
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() >= MAX_CONNECT_HEAD_BYTES {
            return Err(DexError::proxy("CONNECT request header too large"));
        }
        let mut tmp = [0u8; 1024];
        let n = stream.read(&mut tmp).await.map_err(DexError::Io)?;
        if n == 0 {
            return Err(DexError::proxy("Unexpected EOF during CONNECT request"));
        }
        buf.extend_from_slice(&tmp[..n]);
    };

    let head = std::str::from_utf8(&buf[..header_end])
        .map_err(|e| DexError::proxy(format!("Invalid UTF-8 in CONNECT request: {e}")))?;
    let first_line = head
        .lines()
        .next()
        .ok_or_else(|| DexError::proxy("Empty CONNECT request"))?;

    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let authority = parts
        .next()
        .ok_or_else(|| DexError::proxy("Missing CONNECT target authority"))?;
    if !method.eq_ignore_ascii_case("CONNECT") {
        return Err(DexError::proxy(format!(
            "Expected CONNECT method, got {method}"
        )));
    }

    let (host, port) = parse_authority(authority)?;
    let leftover = buf[header_end + 4..].to_vec();
    Ok((host, port, leftover))
}

fn parse_authority(authority: &str) -> DexResult<(String, u16)> {
    if let Some(stripped) = authority.strip_prefix('[') {
        if let Some((ip, rest)) = stripped.split_once(']') {
            let port = rest
                .strip_prefix(':')
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(443);
            return Ok((ip.to_string(), port));
        }
        return Err(DexError::proxy(format!(
            "Invalid IPv6 authority: {authority}"
        )));
    }

    if let Some((host, port_str)) = authority.rsplit_once(':') {
        let port = port_str
            .parse::<u16>()
            .map_err(|_| DexError::proxy(format!("Invalid port in CONNECT target: {authority}")))?;
        return Ok((host.to_string(), port));
    }

    Ok((authority.to_string(), 443))
}

fn should_intercept_host(host: &str, extra_hosts: &[String]) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    for suffix in DEFAULT_INTERCEPT_SUFFIXES {
        if lower == *suffix || lower.ends_with(&format!(".{suffix}")) {
            return true;
        }
    }
    for extra in extra_hosts {
        let extra_lower = extra.trim().to_ascii_lowercase();
        if lower == extra_lower || lower.ends_with(&format!(".{extra_lower}")) {
            return true;
        }
    }
    false
}
