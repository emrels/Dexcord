//! Integration tests for the Dexcord proxy (`dexproxy`).
//!
//! Covers HTTP CONNECT tunneling, MITM REST interception (pass / modify /
//! synthesize / suppress), and Gateway WebSocket frame interception against
//! local mock upstream servers.

use dexcore::{DexConfig, ProxyConfig};
use dexproxy::{
    BoxFuture, GatewayDirection, GatewayMessage, InterceptAction, ProxyInterceptor, ProxyOptions,
    ProxyServer, RestRequest, RestRequestAction, RestResponse, RestResponseAction,
};
use futures_util::{SinkExt, StreamExt};
use rcgen::{
    date_time_ymd, BasicConstraints, CertificateParams, DistinguishedName, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::client::TlsStream;
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tokio_tungstenite::tungstenite::Message;

const TEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Proxy instance bound to an ephemeral port with a throwaway CA.
struct TestProxy {
    addr: SocketAddr,
    ca: CertificateDer<'static>,
    _data_dir: TempDir,
}

impl TestProxy {
    async fn start(
        interceptor: Arc<dyn ProxyInterceptor>,
        extra_roots: Vec<CertificateDer<'static>>,
        overrides: HashMap<String, SocketAddr>,
    ) -> Self {
        let data_dir = tempfile::tempdir().expect("tempdir");
        let mut config = DexConfig::default();
        config.proxy = ProxyConfig {
            enabled: true,
            bind_addr: "127.0.0.1".to_string(),
            port: 0,
            ca_cert_path: Some(data_dir.path().join("ca.der")),
            ca_key_path: Some(data_dir.path().join("ca-key.der")),
            discord_path: None,
            auto_launch: false,
        };

        let options = ProxyOptions {
            interceptor: Some(interceptor),
            extra_upstream_roots: extra_roots,
            upstream_overrides: overrides,
            extra_intercept_hosts: Vec::new(),
        };

        let server = Arc::new(
            ProxyServer::with_options(config, options)
                .await
                .expect("proxy server"),
        );
        let ca = server.ca_cert().clone();
        let (listener, addr) = server.bind().await.expect("bind proxy");
        tokio::spawn(async move {
            let _ = server.serve(listener).await;
        });

        Self {
            addr,
            ca,
            _data_dir: data_dir,
        }
    }

    async fn connect_tcp(&self, authority: &str) -> TcpStream {
        let mut tcp = TcpStream::connect(self.addr).await.expect("connect proxy");
        let request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n");
        tcp.write_all(request.as_bytes())
            .await
            .expect("write CONNECT");

        let mut head = Vec::new();
        loop {
            let mut byte = [0u8; 1];
            let n = tcp.read(&mut byte).await.expect("read CONNECT response");
            assert_eq!(n, 1, "proxy closed before completing CONNECT response");
            head.push(byte[0]);
            if head.ends_with(b"\r\n\r\n") {
                break;
            }
        }

        let head = String::from_utf8(head).expect("CONNECT response is UTF-8");
        assert!(
            head.starts_with("HTTP/1.1 200"),
            "CONNECT was rejected: {head}"
        );
        tcp
    }

    async fn connect_tls(&self, authority: &str, host: &str) -> TlsStream<TcpStream> {
        let tcp = self.connect_tcp(authority).await;
        let mut roots = RootCertStore::empty();
        roots.add(self.ca.clone()).expect("trust proxy CA");
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
            .expect("TLS client versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = TlsConnector::from(Arc::new(config));
        connector
            .connect(ServerName::try_from(host.to_string()).expect("SNI"), tcp)
            .await
            .expect("TLS handshake through proxy")
    }
}

/// Build a self-signed-at-the-root CA plus a leaf for `host`, returning the
/// upstream TLS acceptor and the CA DER that the proxy must trust.
fn upstream_tls(host: &str) -> (TlsAcceptor, CertificateDer<'static>) {
    let ca_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("CA key");
    let mut ca_params =
        CertificateParams::new(vec!["test-upstream-ca".to_string()]).expect("CA params");
    ca_params.distinguished_name = DistinguishedName::new();
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca_params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    ca_params.not_before = date_time_ymd(2025, 1, 1);
    ca_params.not_after = date_time_ymd(2035, 1, 1);
    let ca_cert = ca_params.self_signed(&ca_key).expect("CA cert");
    let ca_der = ca_cert.der().to_vec();

    let leaf_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("leaf key");
    let leaf_key_der = leaf_key.serialize_der();
    let mut leaf_params = CertificateParams::new(vec![host.to_string()]).expect("leaf params");
    leaf_params.distinguished_name = DistinguishedName::new();
    leaf_params.not_before = date_time_ymd(2025, 1, 1);
    leaf_params.not_after = date_time_ymd(2035, 1, 1);
    let ca_issuer = Issuer::from_params(&ca_params, &ca_key);
    let leaf_cert = leaf_params
        .signed_by(&leaf_key, &ca_issuer)
        .expect("sign leaf");
    let leaf_der = leaf_cert.der().to_vec();

    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .expect("TLS server versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(leaf_der)],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key_der)),
        )
        .expect("upstream TLS config");

    (
        TlsAcceptor::from(Arc::new(config)),
        CertificateDer::from(ca_der),
    )
}

/// Spawn a mock HTTPS upstream that answers each request with a JSON body
/// describing the request method and path.
async fn spawn_rest_upstream(host: &str) -> (SocketAddr, CertificateDer<'static>) {
    let (acceptor, root) = upstream_tls(host);
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind upstream");
    let addr = listener.local_addr().expect("upstream addr");

    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(tcp).await else {
                    return;
                };
                let Ok(head) = read_http_head(&mut tls).await else {
                    return;
                };
                let mut parts = head.lines().next().unwrap_or("").split_whitespace();
                let method = parts.next().unwrap_or("GET").to_string();
                let path = parts.next().unwrap_or("/").to_string();
                let body = format!("{{\"ok\":true,\"method\":\"{method}\",\"path\":\"{path}\"}}");
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = tls.write_all(response.as_bytes()).await;
                let _ = tls.flush().await;
                let _ = tls.shutdown().await;
            });
        }
    });

    (addr, root)
}

async fn read_http_head<S: AsyncReadExt + Unpin>(stream: &mut S) -> std::io::Result<String> {
    let mut buf = Vec::new();
    loop {
        let mut byte = [0u8; 1];
        let n = stream.read(&mut byte).await?;
        if n == 0 {
            break;
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

/// Read a complete HTTP/1.1 response (headers + Content-Length body).
async fn read_http_response<S: AsyncReadExt + Unpin>(stream: &mut S) -> (u16, String) {
    let head = read_http_head(stream).await.expect("response head");
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .expect("status code");

    let content_length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        stream.read_exact(&mut body).await.expect("response body");
    }
    (status, String::from_utf8_lossy(&body).to_string())
}

/// Interceptor that records REST requests and forwards everything unchanged.
struct RecordingRest {
    requests: Mutex<Vec<RestRequest>>,
}

impl RecordingRest {
    fn new() -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
        }
    }
}

impl ProxyInterceptor for RecordingRest {
    fn on_rest_request(&self, req: RestRequest) -> BoxFuture<'_, RestRequestAction> {
        self.requests.lock().expect("lock").push(req);
        Box::pin(async { RestRequestAction::Pass })
    }
}

/// Interceptor that rewrites every successful REST response.
struct RewritingRest;

impl ProxyInterceptor for RewritingRest {
    fn on_rest_response<'a>(
        &'a self,
        _req: &'a RestRequest,
        _resp: RestResponse,
    ) -> BoxFuture<'a, RestResponseAction> {
        Box::pin(async {
            RestResponseAction::Modify(RestResponse {
                status: 201,
                reason: "Created".to_string(),
                headers: http::HeaderMap::new(),
                body: br#"{"modified":true}"#.to_vec(),
            })
        })
    }
}

/// Interceptor that suppresses every REST response.
struct SuppressingRest;

impl ProxyInterceptor for SuppressingRest {
    fn on_rest_response<'a>(
        &'a self,
        _req: &'a RestRequest,
        _resp: RestResponse,
    ) -> BoxFuture<'a, RestResponseAction> {
        Box::pin(async { RestResponseAction::Suppress })
    }
}

/// Interceptor that answers REST requests locally without contacting upstream.
struct SynthesizingRest;

impl ProxyInterceptor for SynthesizingRest {
    fn on_rest_request(&self, _req: RestRequest) -> BoxFuture<'_, RestRequestAction> {
        Box::pin(async {
            RestRequestAction::Respond(RestResponse {
                status: 200,
                reason: "OK".to_string(),
                headers: http::HeaderMap::new(),
                body: br#"{"synthetic":true}"#.to_vec(),
            })
        })
    }
}

/// Interceptor that rewrites Gateway frames and records what it saw.
struct RewritingGateway {
    seen: Mutex<Vec<(GatewayDirection, String)>>,
}

impl RewritingGateway {
    fn new() -> Self {
        Self {
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl ProxyInterceptor for RewritingGateway {
    fn on_gateway_message(&self, msg: GatewayMessage) -> BoxFuture<'_, InterceptAction<Message>> {
        if let Message::Text(text) = &msg.frame {
            self.seen
                .lock()
                .expect("lock")
                .push((msg.direction, text.clone()));

            if msg.direction == GatewayDirection::ServerToClient && text.contains("READY") {
                return Box::pin(async {
                    InterceptAction::Modify(Message::Text(
                        r#"{"op":0,"t":"READY_MODIFIED","d":{}}"#.to_string(),
                    ))
                });
            }

            if msg.direction == GatewayDirection::ClientToServer {
                let modified = format!("{text}-modified");
                return Box::pin(async move { InterceptAction::Modify(Message::Text(modified)) });
            }
        }
        Box::pin(async { InterceptAction::Pass })
    }
}

/// Spawn a plain TCP echo server used for CONNECT passthrough tests.
async fn spawn_echo_upstream() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind echo");
    let addr = listener.local_addr().expect("echo addr");
    tokio::spawn(async move {
        loop {
            let Ok((mut tcp, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                loop {
                    match tcp.read(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => {
                            if tcp.write_all(&buf[..n]).await.is_err() {
                                return;
                            }
                        }
                    }
                }
            });
        }
    });
    addr
}

/// Spawn a mock TLS WebSocket upstream that announces READY and echoes frames.
async fn spawn_gateway_upstream(host: &str) -> (SocketAddr, CertificateDer<'static>) {
    let (acceptor, root) = upstream_tls(host);
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind gateway");
    let addr = listener.local_addr().expect("gateway addr");

    tokio::spawn(async move {
        let Ok((tcp, _)) = listener.accept().await else {
            return;
        };
        let Ok(tls) = acceptor.accept(tcp).await else {
            return;
        };
        let Ok(mut ws) = tokio_tungstenite::accept_async(tls).await else {
            return;
        };
        let _ = ws
            .send(Message::Text(r#"{"op":0,"t":"READY","d":{}}"#.to_string()))
            .await;
        while let Some(Ok(msg)) = ws.next().await {
            if let Message::Text(text) = msg {
                let _ = ws.send(Message::Text(format!("echo:{text}"))).await;
            }
        }
    });

    (addr, root)
}

fn host_override(host: &str, addr: SocketAddr) -> HashMap<String, SocketAddr> {
    HashMap::from([(format!("{host}:443"), addr)])
}

fn discord_override(addr: SocketAddr) -> HashMap<String, SocketAddr> {
    host_override("discord.com", addr)
}

#[tokio::test]
async fn connect_passthrough_tunnels_non_discord_hosts() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        let echo_addr = spawn_echo_upstream().await;
        let authority = format!("echo.invalid:{}", echo_addr.port());
        let mut overrides = HashMap::new();
        overrides.insert(authority.clone(), echo_addr);

        let proxy =
            TestProxy::start(Arc::new(dexproxy::NoopInterceptor), Vec::new(), overrides).await;
        let mut tcp = proxy.connect_tcp(&authority).await;

        tcp.write_all(b"ping").await.expect("write through tunnel");
        let mut echoed = [0u8; 4];
        tcp.read_exact(&mut echoed).await.expect("read echo");
        assert_eq!(&echoed, b"ping");
    })
    .await
    .expect("test timed out");
}

#[tokio::test]
async fn rest_mitm_forwards_requests_and_responses() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        let (upstream_addr, root) = spawn_rest_upstream("discord.com").await;
        let recorder = Arc::new(RecordingRest::new());
        let proxy = TestProxy::start(
            recorder.clone(),
            vec![root],
            discord_override(upstream_addr),
        )
        .await;

        let mut tls = proxy.connect_tls("discord.com:443", "discord.com").await;
        tls.write_all(b"GET /api/v9/gateway HTTP/1.1\r\nHost: discord.com\r\n\r\n")
            .await
            .expect("write REST request");

        let (status, body) = read_http_response(&mut tls).await;
        assert_eq!(status, 200);
        assert!(body.contains(r#""path":"/api/v9/gateway""#), "body: {body}");
        assert!(body.contains(r#""method":"GET""#), "body: {body}");

        let requests = recorder.requests.lock().expect("lock");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "GET");
        assert_eq!(requests[0].uri, "/api/v9/gateway");
        assert_eq!(requests[0].host, "discord.com");
    })
    .await
    .expect("test timed out");
}

#[tokio::test]
async fn rest_mitm_allows_response_modification() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        let (upstream_addr, root) = spawn_rest_upstream("discord.com").await;
        let proxy = TestProxy::start(
            Arc::new(RewritingRest),
            vec![root],
            discord_override(upstream_addr),
        )
        .await;

        let mut tls = proxy.connect_tls("discord.com:443", "discord.com").await;
        tls.write_all(b"GET /api/v9/users/@me HTTP/1.1\r\nHost: discord.com\r\n\r\n")
            .await
            .expect("write REST request");

        let (status, body) = read_http_response(&mut tls).await;
        assert_eq!(status, 201);
        assert_eq!(body, r#"{"modified":true}"#);
    })
    .await
    .expect("test timed out");
}

#[tokio::test]
async fn rest_mitm_can_suppress_upstream_responses() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        let (upstream_addr, root) = spawn_rest_upstream("discord.com").await;
        let proxy = TestProxy::start(
            Arc::new(SuppressingRest),
            vec![root],
            discord_override(upstream_addr),
        )
        .await;

        let mut tls = proxy.connect_tls("discord.com:443", "discord.com").await;
        tls.write_all(b"GET /api/v9/guilds HTTP/1.1\r\nHost: discord.com\r\n\r\n")
            .await
            .expect("write REST request");

        let (status, body) = read_http_response(&mut tls).await;
        assert_eq!(status, 204);
        assert!(body.is_empty());
    })
    .await
    .expect("test timed out");
}

#[tokio::test]
async fn rest_mitm_can_synthesize_without_upstream() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        // Point upstream at a closed port: a synthetic response must never reach it.
        let offline = {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            listener.local_addr().expect("addr")
        };
        let proxy = TestProxy::start(
            Arc::new(SynthesizingRest),
            Vec::new(),
            discord_override(offline),
        )
        .await;

        let mut tls = proxy.connect_tls("discord.com:443", "discord.com").await;
        tls.write_all(b"GET /api/v9/gateway HTTP/1.1\r\nHost: discord.com\r\n\r\n")
            .await
            .expect("write REST request");

        let (status, body) = read_http_response(&mut tls).await;
        assert_eq!(status, 200);
        assert_eq!(body, r#"{"synthetic":true}"#);
    })
    .await
    .expect("test timed out");
}

#[tokio::test]
async fn gateway_mitm_rewrites_frames_in_both_directions() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        let (upstream_addr, root) = spawn_gateway_upstream("gateway.discord.gg").await;
        let interceptor = Arc::new(RewritingGateway::new());
        let proxy = TestProxy::start(
            interceptor.clone(),
            vec![root],
            host_override("gateway.discord.gg", upstream_addr),
        )
        .await;

        let tls = proxy
            .connect_tls("gateway.discord.gg:443", "gateway.discord.gg")
            .await;
        let request = http::Request::builder()
            .method("GET")
            .uri("wss://gateway.discord.gg/")
            .header("Host", "gateway.discord.gg")
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header(
                "Sec-WebSocket-Key",
                tokio_tungstenite::tungstenite::handshake::client::generate_key(),
            )
            .body(())
            .expect("build WS request");

        let (mut ws, _) = tokio_tungstenite::client_async(request, tls)
            .await
            .expect("WS handshake through proxy");

        let first = ws.next().await.expect("READY frame").expect("READY ok");
        match first {
            Message::Text(text) => assert!(text.contains("READY_MODIFIED"), "got {text}"),
            other => panic!("unexpected first frame: {other:?}"),
        }

        ws.send(Message::Text("hello".to_string()))
            .await
            .expect("send client frame");
        let echoed = ws.next().await.expect("echo frame").expect("echo ok");
        match echoed {
            Message::Text(text) => assert_eq!(text, "echo:hello-modified"),
            other => panic!("unexpected echo frame: {other:?}"),
        }

        let seen = interceptor.seen.lock().expect("lock");
        assert!(seen
            .iter()
            .any(|(dir, text)| { *dir == GatewayDirection::ClientToServer && text == "hello" }));
        assert!(seen.iter().any(|(dir, text)| {
            *dir == GatewayDirection::ServerToClient && text.contains("READY")
        }));
    })
    .await
    .expect("test timed out");
}

#[tokio::test]
async fn sockets_other_than_the_gateway_are_not_shown_to_interceptors() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        const HOST: &str = "remote-auth-gateway.discord.gg";
        let (upstream_addr, root) = spawn_gateway_upstream(HOST).await;
        let interceptor = Arc::new(RewritingGateway::new());
        let proxy = TestProxy::start(
            interceptor.clone(),
            vec![root],
            host_override(HOST, upstream_addr),
        )
        .await;

        let tls = proxy.connect_tls(&format!("{HOST}:443"), HOST).await;
        let request = http::Request::builder()
            .method("GET")
            .uri(format!("wss://{HOST}/"))
            .header("Host", HOST)
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header(
                "Sec-WebSocket-Key",
                tokio_tungstenite::tungstenite::handshake::client::generate_key(),
            )
            .body(())
            .expect("build WS request");
        let (mut ws, _) = tokio_tungstenite::client_async(request, tls)
            .await
            .expect("WS handshake through proxy");

        let first = ws.next().await.expect("READY frame").expect("READY ok");
        assert_eq!(
            first,
            Message::Text(r#"{"op":0,"t":"READY","d":{}}"#.to_string())
        );
        assert!(interceptor.seen.lock().expect("lock").is_empty());
    })
    .await
    .expect("test timed out");
}
