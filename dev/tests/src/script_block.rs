//! What a script plugin keeps Discord from sending. The tests that run one
//! need the built engine (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::dexproxy::{discord_override, read_http_response, TestProxy, TEST_TIMEOUT};
use crate::plugin_privacy::{component, interceptor, SEEN};
use crate::script_plugins::start;
use dexplugin::capability::Capability;
use dexplugin::runtime::{Blockable, GATEWAY_MESSAGE_EXPORT};
use dexproxy::{PluginProxyInterceptor, ProxyInterceptor, RestRequest, RestRequestAction};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;

const BOTH: &str = r#"export default (dx) => { dx.block("typing"); dx.block("analytics"); };"#;
const TYPING: &str = "/api/v9/channels/7/typing";
const SCIENCE: &str = "/api/v9/science";

/// Whether a request is stopped with plugins of `sources` running.
async fn stopped(sources: &[&str], host: &str, method: &str, uri: &str) -> bool {
    let mut interceptor = PluginProxyInterceptor::new();
    for source in sources {
        interceptor.add_plugin(start(r#""block""#, source).await.unwrap());
    }
    let request = RestRequest {
        method: method.into(),
        uri: uri.into(),
        host: host.into(),
        headers: http::HeaderMap::new(),
        body: br#"{"token":"t","events":[]}"#.to_vec(),
    };
    match interceptor.on_rest_request(request).await {
        RestRequestAction::Respond(answer) => {
            assert_eq!((answer.status, answer.body.len()), (204, 0));
            true
        }
        _ => false,
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_blocks_what_it_names_and_nothing_else() {
    for uri in [
        TYPING,
        SCIENCE,
        "/api/v9/metrics",
        "/api/v10/metrics/v2?a=b",
    ] {
        assert!(stopped(&[BOTH], "discord.com", "POST", uri).await, "{uri}");
    }
    for (host, method, uri) in [
        ("discord.com", "GET", SCIENCE),
        ("discord.com", "POST", "/api/v9/channels/7/messages"),
        ("discord.com", "POST", "/api/v9/channels/7/typing/x"),
        ("discord.com", "POST", "/api/v9/users/science"),
        ("discord.com", "POST", "/api/v9/auth/login"),
        ("discord.com", "POST", "/science"),
        ("cdn.discordapp.com", "POST", SCIENCE),
    ] {
        let passed = !stopped(&[BOTH], host, method, uri).await;
        assert!(passed, "{method} {host}{uri}");
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_blocks_add_up_until_each_is_removed() {
    let typing = r#"export default (dx) => { dx.block("typing"); };"#;
    let none = "export default () => {};";
    let blocked = |sources: Vec<&'static str>, uri| async move {
        stopped(&sources, "discord.com", "POST", uri).await
    };
    assert!(!blocked(vec![typing], SCIENCE).await);
    assert!(!blocked(vec![none], TYPING).await);
    // Whichever plugin it is.
    assert!(blocked(vec![none, typing], TYPING).await);

    let one_left = r#"export default (dx) => {
        const first = dx.block("typing");
        dx.block("typing");
        first.remove();
        dx.block("analytics").remove();
    };"#;
    assert!(blocked(vec![one_left], TYPING).await);
    assert!(!blocked(vec![one_left], SCIENCE).await);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_cannot_block_without_the_permission_or_by_address() {
    let error = start(r#""outgoing""#, BOTH).await.unwrap_err().to_string();
    assert!(error.contains("needs the permission"), "{error}");
    for bad in [
        r#"dx.block("/api/v9/science")"#,
        "dx.block()",
        r#"for (let n = 0; n < 17; n++) dx.block("typing")"#,
        // Blocking gives no sight of messages.
        r#"dx.on("messageSend", () => {})"#,
    ] {
        let source = format!("export default (dx) => {{ {bad}; }};");
        assert!(start(r#""block""#, &source).await.is_err(), "{bad}");
    }
    let most = r#"export default (dx) => {
        for (let n = 0; n < 15; n++) dx.block("typing");
        dx.block("typing").remove();
        dx.block("analytics");
    };"#;
    assert!(start(r#""block""#, most).await.is_ok());
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_goes_blocks_nothing_more() {
    let request = || RestRequest {
        method: "POST".into(),
        uri: TYPING.into(),
        host: "discord.com".into(),
        headers: http::HeaderMap::new(),
        body: Vec::new(),
    };
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(start(r#""block""#, BOTH).await.unwrap());
    let before = interceptor.on_rest_request(request()).await;
    assert!(matches!(before, RestRequestAction::Respond(_)));
    interceptor.sync(Vec::new()).await.unwrap();
    let after = interceptor.on_rest_request(request()).await;
    assert!(!matches!(after, RestRequestAction::Respond(_)));

    let stops = r#"export default (dx) => { dx.block("typing"); dx.on("stop", () => {}); };"#;
    let mut plugin = start(r#""block""#, stops).await.unwrap();
    assert!(plugin.blocks(Blockable::Typing));
    plugin.stop().await.unwrap();
    assert!(!plugin.blocks(Blockable::Typing));
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_block_hides_the_request_from_plugins_before_it() {
    // Changes the first request it is shown, and no later one.
    let first = format!(
        "(i32.store (i32.const 0) (i32.const 1024))
         (i32.store (i32.const 4) (i32.mul (i32.eqz (i32.load (i32.const 8))) (i32.const {})))
         (i32.store (i32.const 8) (i32.const 1))
         (i32.const 0)",
        SEEN.len()
    );
    let wat = component("on-rest-request", &["json"], SEEN, &first);
    for (blocking, changed) in [(true, true), (false, false)] {
        let mut probe = interceptor(Capability::Rest, &wat).await;
        if blocking {
            probe.add_plugin(start(r#""block""#, BOTH).await.unwrap());
        }
        let mut last = Vec::new();
        for uri in [TYPING, "/api/v9/channels/7"] {
            let request = RestRequest {
                method: "POST".into(),
                uri: uri.into(),
                host: "discord.com".into(),
                headers: http::HeaderMap::new(),
                body: b"own".to_vec(),
            };
            if let RestRequestAction::Modify(out) = probe.on_rest_request(request).await {
                last = out.body;
            }
        }
        assert_eq!(last != b"own", changed, "blocking: {blocking}");
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_stays_stopped_blocks_nothing() {
    let failing = r#"export default (dx) => {
        dx.block("typing");
        dx.on("messageCreate", () => { for (;;) {} });
    };"#;
    let mut plugin = start(r#""block", "messages.read""#, failing).await.unwrap();
    let created = r#"{"op":0,"s":1,"t":"MESSAGE_CREATE","d":{"id":"1","channel_id":"2","content":"a","author":{"id":"3","username":"u"}}}"#;
    while plugin.has_export(GATEWAY_MESSAGE_EXPORT) {
        // It starts over after a failure, and is still blocking by then.
        assert!(plugin.blocks(Blockable::Typing));
        assert!(plugin.on_gateway_message("s2c", created).await.is_err());
    }
    assert!(!plugin.blocks(Blockable::Typing));
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_block_is_answered_without_reaching_discord() {
    // Nothing listens there: what is sent on gets no answer.
    let offline = {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap()
    };
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(start(r#""block""#, BOTH).await.unwrap());
    let proxy =
        TestProxy::start(Arc::new(interceptor), Vec::new(), discord_override(offline)).await;
    tokio::time::timeout(TEST_TIMEOUT, async {
        let mut tls = proxy.connect_tls("discord.com:443", "discord.com").await;
        // On one connection, which must stay usable after each.
        for uri in [TYPING, SCIENCE, TYPING] {
            let request = format!(
                "POST {uri} HTTP/1.1\r\nHost: discord.com\r\nContent-Length: 2\r\n\r\n{{}}"
            );
            tls.write_all(request.as_bytes()).await.unwrap();
            let (status, body) = read_http_response(&mut tls).await;
            assert_eq!((status, body.as_str()), (204, ""), "{uri}");
        }
    })
    .await
    .expect("test timed out");
}
