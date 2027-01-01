//! How the proxy signs a session in for the directory, and answers scripts
//! from it. The test that runs a script needs the built engine
//! (`dev/build-js.ps1`): `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::dexproxy::{open_gateway, upstream_tls, Packer, Unpacker, TEST_TIMEOUT};
use crate::directory::{initial_guild, ready};
use dexproxy::{BoxFuture, FullState, ProxyInterceptor};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const QUERY: &str = "encoding=json&v=9&compress=zstd-stream";

/// What a plugin wants, switched as the test goes.
#[derive(Default)]
struct Wants(AtomicU8);

impl Wants {
    const NOTHING: u8 = 0;
    const UNASKED: u8 = 1;
    const ASKED: u8 = 2;

    fn new(state: u8) -> Arc<Self> {
        Arc::new(Self(AtomicU8::new(state)))
    }
}

impl ProxyInterceptor for Wants {
    fn reads_server_messages(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }

    fn full_state(&self) -> BoxFuture<'_, FullState> {
        Box::pin(async {
            match self.0.load(Ordering::SeqCst) {
                Self::UNASKED => FullState::Unasked,
                Self::ASKED => FullState::Asked,
                _ => FullState::NotWanted,
            }
        })
    }

    fn asked_full_state(&self) {
        self.0.store(Self::ASKED, Ordering::SeqCst);
    }
}

/// A Gateway that greets and passes on what it is sent.
async fn upstream() -> (
    SocketAddr,
    rustls::pki_types::CertificateDer<'static>,
    mpsc::UnboundedReceiver<Value>,
) {
    let (acceptor, root) = upstream_tls("gateway.discord.gg");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (told, heard) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.expect("accept");
        let tls = acceptor.accept(tcp).await.expect("TLS");
        let mut ws = tokio_tungstenite::accept_async(tls).await.expect("WS");
        let hello = Packer::new("zstd-stream").pack(r#"{"op":10,"d":{}}"#);
        let _ = ws.send(Message::Binary(hello)).await;
        while let Some(Ok(msg)) = ws.next().await {
            if let Message::Text(text) = msg {
                let _ = told.send(serde_json::from_str(&text).expect("JSON"));
            }
        }
    });
    (addr, root, heard)
}

fn identify() -> Value {
    json!({ "op": 2, "d": {
        "token": "t", "capabilities": 5,
        "client_state": { "guild_versions": { "10": 7 }, "api_code_version": 1 },
    }})
}

fn resume() -> Value {
    json!({ "op": 6, "d": { "token": "t", "session_id": "s", "seq": 3 } })
}

/// What the client's sign-in of [`identify`] is to arrive as.
fn unnamed() -> Value {
    let mut frame = identify();
    frame["d"]["client_state"]["guild_versions"] = json!({});
    frame
}

#[tokio::test]
async fn a_sign_in_names_no_cached_server_only_while_wanted() {
    for (state, arrives) in [
        (Wants::NOTHING, identify()),
        (Wants::UNASKED, unnamed()),
        (Wants::ASKED, unnamed()),
    ] {
        tokio::time::timeout(TEST_TIMEOUT, async {
            let (addr, root, mut heard) = upstream().await;
            let (_proxy, mut ws) = open_gateway(Wants::new(state), addr, root, QUERY).await;
            let _hello = ws.next().await.expect("frame").expect("frame ok");
            let sent = Message::Text(identify().to_string());
            ws.send(sent).await.expect("send");
            assert_eq!(heard.recv().await.expect("upstream"), arrives, "{state}");
        })
        .await
        .expect("test timed out");
    }
}

#[tokio::test]
async fn a_resume_is_turned_into_a_sign_in_where_one_is_owed() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        let (addr, root, mut heard) = upstream().await;
        let wants = Wants::new(Wants::UNASKED);
        let (_proxy, mut ws) = open_gateway(wants, addr, root, QUERY).await;
        let mut unpacker = Unpacker::new("zstd-stream");
        let Some(Ok(Message::Binary(hello))) = ws.next().await else {
            panic!("no greeting");
        };
        unpacker.unpack(&hello);
        let sent = Message::Text(resume().to_string());
        ws.send(sent).await.expect("send");
        let Some(Ok(Message::Binary(answer))) = ws.next().await else {
            panic!("no answer");
        };
        // The proxy's stream carries on from the greeting it packed.
        let answer: Value = serde_json::from_str(&unpacker.unpack(&answer)).expect("JSON");
        assert_eq!(answer["op"], 9);
        assert_eq!(answer["d"], false);
        let sent = Message::Text(identify().to_string());
        ws.send(sent).await.expect("send");
        // The first the server hears: it was not told of the resume.
        assert_eq!(heard.recv().await.expect("upstream"), unnamed());
    })
    .await
    .expect("test timed out");
}

#[tokio::test]
async fn a_resume_goes_through_once_a_sign_in_was_asked_for() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        let (addr, root, mut heard) = upstream().await;
        let (_proxy, mut ws) = open_gateway(Wants::new(Wants::ASKED), addr, root, QUERY).await;
        let _hello = ws.next().await.expect("frame").expect("frame ok");
        let sent = Message::Text(resume().to_string());
        ws.send(sent).await.expect("send");
        assert_eq!(heard.recv().await.expect("upstream"), resume());
    })
    .await
    .expect("test timed out");
}

#[tokio::test]
async fn a_plugin_switched_on_after_the_sign_in_gets_a_new_session() {
    tokio::time::timeout(TEST_TIMEOUT, async {
        let (addr, root, mut heard) = upstream().await;
        let wants = Wants::new(Wants::NOTHING);
        let (_proxy, mut ws) = open_gateway(wants.clone(), addr, root, QUERY).await;
        let _hello = ws.next().await.expect("frame").expect("frame ok");
        let sent = Message::Text(identify().to_string());
        ws.send(sent).await.expect("send");
        let _identified = heard.recv().await.expect("upstream");
        wants.0.store(Wants::UNASKED, Ordering::SeqCst);
        match ws.next().await.expect("frame").expect("frame ok") {
            Message::Close(Some(close)) => assert_eq!(u16::from(close.code), 4000),
            other => panic!("unexpected frame: {other:?}"),
        }
    })
    .await
    .expect("test timed out");
}

/// Keeps the deletion of a message only if every lookup is as it should be.
const ASKS: &str = r#"export default (dx) => {
    dx.on("messageDelete", (event) => {
        const server = dx.guilds.get("10");
        const right =
            dx.users.me().name === "Me" &&
            dx.users.get("200").relationship === "friend" &&
            server.name === "Server" &&
            server.roles[0].name === "Admin" &&
            dx.channels.get(server.channelIds[0]).name === "general" &&
            dx.members.get("10", "100").nick === "Boss" &&
            dx.voice.get("100") === undefined &&
            dx.users.get("999") === undefined;
        if (right) event.keep();
    });
};"#;

#[tokio::test]
async fn a_sign_in_of_the_client_drops_what_came_ahead_of_an_earlier_one() {
    use dexproxy::{GatewayDirection, GatewayMessage, PluginProxyInterceptor};
    let interceptor = PluginProxyInterceptor::new();
    let directory = interceptor.directory();
    directory.apply(&initial_guild().to_string());
    let sign_in = GatewayMessage {
        direction: GatewayDirection::ClientToServer,
        frame: Message::Text(identify().to_string()),
    };
    interceptor.on_gateway_message(sign_in).await;
    directory.apply(&ready().to_string());
    // Only the one the sign-in itself lists.
    assert_eq!(directory.counts().guilds, 1);
}

#[tokio::test]
#[ignore = "needs the built engine, see dev/build-js.ps1"]
async fn script_directory_answers_from_what_the_server_sent() {
    use dexproxy::{GatewayDirection, GatewayMessage, InterceptAction, PluginProxyInterceptor};
    let mut interceptor = PluginProxyInterceptor::new();
    let permissions = r#""directory", "messages""#;
    let instance = instance(&interceptor, permissions, ASKS).await;
    interceptor.add_plugin(instance);
    assert_eq!(interceptor.full_state().await, FullState::Unasked);
    assert!(interceptor.reads_server_messages().await);
    interceptor.asked_full_state();
    assert_eq!(interceptor.full_state().await, FullState::Asked);

    interceptor
        .observe_server_message(&ready().to_string())
        .await;
    let deleted = json!({ "op": 0, "t": "MESSAGE_DELETE", "d": {
        "id": "1", "channel_id": "20", "guild_id": "10",
    }});
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: Message::Text(deleted.to_string()),
        })
        .await;
    assert!(matches!(action, InterceptAction::Suppress), "{action:?}");

    // Nothing is held once no plugin may ask, and the next one to owes a new
    // sign-in.
    let directory = interceptor.directory();
    assert!(directory.is_filled());
    assert!(interceptor.remove_plugin("demo"));
    assert!(!directory.is_filled());
    assert_eq!(interceptor.full_state().await, FullState::NotWanted);
    interceptor
        .observe_server_message(&ready().to_string())
        .await;
    assert!(!directory.is_filled());
}

#[tokio::test]
#[ignore = "needs the built engine, see dev/build-js.ps1"]
async fn script_directory_is_held_only_while_a_synced_plugin_may_ask() {
    use dexproxy::PluginProxyInterceptor;
    let interceptor = PluginProxyInterceptor::new();
    let asks = || {
        let plugin = plugin(r#""directory", "messages""#, ASKS);
        vec![(plugin, Default::default())]
    };
    interceptor.sync(asks()).await.expect("sync");
    assert_eq!(interceptor.full_state().await, FullState::Unasked);
    interceptor.asked_full_state();
    interceptor
        .observe_server_message(&ready().to_string())
        .await;
    // One that keeps running keeps what is held.
    interceptor.sync(asks()).await.expect("sync");
    assert_eq!(interceptor.full_state().await, FullState::Asked);
    assert!(interceptor.directory().is_filled());

    interceptor.sync(Vec::new()).await.expect("sync");
    assert_eq!(interceptor.full_state().await, FullState::NotWanted);
    assert!(!interceptor.directory().is_filled());
    interceptor.sync(asks()).await.expect("sync");
    assert_eq!(interceptor.full_state().await, FullState::Unasked);
}

fn plugin(permissions: &str, source: &str) -> dexplugin::LoadedPlugin {
    dexplugin::LoadedPlugin {
        manifest: crate::script_plugins::manifest(permissions, "").unwrap(),
        path: std::env::temp_dir(),
        code: source.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    }
}

/// A script plugin whose runtime answers from the interceptor's directory.
async fn instance(
    interceptor: &dexproxy::PluginProxyInterceptor,
    permissions: &str,
    source: &str,
) -> dexplugin::runtime::PluginInstance {
    use dexplugin::runtime::{PluginRuntime, RuntimeOptions};
    let plugin = plugin(permissions, source);
    let runtime = PluginRuntime::with_options(RuntimeOptions {
        directory: interceptor.directory(),
        ..RuntimeOptions::default()
    })
    .unwrap();
    runtime.instantiate(&plugin).await.expect("starts")
}
