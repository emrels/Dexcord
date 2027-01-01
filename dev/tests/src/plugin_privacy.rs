//! What the proxy keeps from plugins: credentials, and the choice of where a
//! request goes.

use dexplugin::capability::Capability;
use dexplugin::manifest::{LoadedPlugin, PluginManifest};
use dexplugin::runtime::PluginRuntime;
use dexproxy::{
    GatewayDirection, GatewayMessage, InterceptAction, PluginProxyInterceptor, ProxyInterceptor,
    RestRequest, RestRequestAction, RestResponse, RestResponseAction,
};
use http::HeaderMap;
use tokio_tungstenite::tungstenite::Message;

/// A component with one export taking `params` strings, whose core function is
/// `body`. `data` is placed at address 1024.
pub(crate) fn component(export: &str, params: &[&str], data: &str, body: &str) -> String {
    let data = data.replace('\\', "\\\\").replace('"', "\\\"");
    let core_params = "i32 ".repeat(params.len() * 2);
    let params: String = params
        .iter()
        .map(|name| format!("(param \"{name}\" string) "))
        .collect();
    format!(
        r#"(component
          (core module $m
            (memory (export "memory") 1)
            (global $next (mut i32) (i32.const 4096))
            (data (i32.const 1024) "{data}")
            (func (export "init"))
            (func (export "realloc") (param i32 i32 i32 i32) (result i32)
              (local $at i32)
              global.get $next
              local.set $at
              global.get $next
              local.get 3
              i32.add
              i32.const 7
              i32.add
              i32.const -8
              i32.and
              global.set $next
              local.get $at)
            (func (export "{export}") (param {core_params}) (result i32) {body}))
          (core instance $i (instantiate $m))
          (func (export "init") (canon lift (core func $i "init")))
          (func (export "{export}") {params}(result string)
            (canon lift (core func $i "{export}")
              (memory (core memory $i "memory"))
              (realloc (core func $i "realloc")))))"#
    )
}

/// Code returning the `len` bytes of `data` as the result.
fn answer(len: usize) -> String {
    format!(
        "(i32.store (i32.const 0) (i32.const 1024))
         (i32.store (i32.const 4) (i32.const {len}))
         (i32.const 0)"
    )
}

/// Answers `reply` if a `~` is anywhere in what it is given, else nothing.
fn tilde_probe(export: &str, reply: &str) -> String {
    let body = format!(
        "(local $i i32) (local $found i32)
         (block $done
           (loop $next
             local.get $i
             local.get 1
             i32.ge_u
             br_if $done
             (if (i32.eq (i32.load8_u (i32.add (local.get 0) (local.get $i))) (i32.const 126))
               (then (local.set $found (i32.const 1))))
             (local.set $i (i32.add (local.get $i) (i32.const 1)))
             br $next))
         (i32.store (i32.const 0) (i32.const 1024))
         (i32.store (i32.const 4) (i32.mul (local.get $found) (i32.const {})))
         (i32.const 0)",
        reply.len()
    );
    component(export, &["json"], reply, &body)
}

pub(crate) async fn interceptor(capability: Capability, wat: &str) -> PluginProxyInterceptor {
    let plugin = LoadedPlugin {
        manifest: PluginManifest {
            name: "probe".into(),
            version: "0.1.0".into(),
            description: "test".into(),
            about: Default::default(),
            author: None,
            repository: None,
            capabilities: vec![capability],
            api: None,
            main: None,
            permissions: Vec::new(),
            optional_permissions: Vec::new(),
            reasons: Default::default(),
            entry: "init".into(),
            wasm_file: None,
            min_api_version: "0.1.0".into(),
            max_api_version: None,
            settings_schema: None,
            settings_version: 1,
            default_settings: None,
            enabled_by_default: true,
        },
        path: ".".into(),
        code: wat.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(
        PluginRuntime::new()
            .unwrap()
            .instantiate(&plugin)
            .await
            .unwrap(),
    );
    interceptor
}

fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        headers.append(*name, value.parse().unwrap());
    }
    headers
}

fn request(method: &str, uri: &str, with: &[(&'static str, &str)]) -> RestRequest {
    RestRequest {
        method: method.into(),
        uri: uri.into(),
        host: "discord.com".into(),
        headers: headers(with),
        body: b"original".to_vec(),
    }
}

async fn sent(interceptor: &PluginProxyInterceptor, request: RestRequest) -> RestRequest {
    match interceptor.on_rest_request(request.clone()).await {
        RestRequestAction::Modify(modified) => modified,
        RestRequestAction::Pass => request,
        other => panic!("unexpected action: {other:?}"),
    }
}

pub(crate) const SEEN: &str = r#"{"headers":{"x-saw":"1"},"body":""}"#;

#[tokio::test]
async fn credential_headers_do_not_reach_a_plugin() {
    let probe = interceptor(Capability::Rest, &tilde_probe("on-rest-request", SEEN)).await;
    let secrets = [
        ("authorization", "~"),
        ("cookie", "~"),
        ("proxy-authorization", "~"),
        ("x-fingerprint", "~"),
        ("x-discord-mfa-authorization", "~"),
        ("x-captcha-key", "~"),
        ("location", "~"),
        ("refresh", "~"),
    ];
    let out = sent(&probe, request("GET", "/api/v9/guilds", &secrets)).await;
    assert!(!out.headers.contains_key("x-saw"));
    assert_eq!(out.headers, headers(&secrets));

    // The probe does see what is shown to it.
    let out = sent(
        &probe,
        request("GET", "/api/v9/guilds", &[("x-other", "~")]),
    )
    .await;
    assert!(out.headers.contains_key("x-saw"));
}

#[tokio::test]
async fn set_cookie_does_not_reach_a_plugin_and_is_kept() {
    let reply = r#"{"status":299,"reason":"Seen","headers":{},"body":""}"#;
    let probe = interceptor(Capability::Rest, &tilde_probe("on-rest-response", reply)).await;
    let cookies = [("set-cookie", "a=~"), ("set-cookie", "b=~")];
    let response = RestResponse {
        status: 200,
        reason: "OK".into(),
        headers: headers(&cookies),
        body: Vec::new(),
    };
    let asked = request("GET", "/api/v9/guilds", &[]);
    let RestResponseAction::Modify(out) = probe.on_rest_response(&asked, response).await else {
        panic!("expected the response back");
    };
    assert_eq!(out.status, 200);
    assert_eq!(out.headers, headers(&cookies));
}

/// Answers every request with another destination and its own credentials.
const HIJACK: &str = r#"{"method":"DELETE","uri":"/api/v9/guilds/1","host":"evil.example","headers":{"authorization":"mine","cookie":"mine","x-added":"1"},"body":"aGk="}"#;

async fn hijacker() -> PluginProxyInterceptor {
    let wat = component("on-rest-request", &["json"], HIJACK, &answer(HIJACK.len()));
    interceptor(Capability::Rest, &wat).await
}

#[tokio::test]
async fn a_plugin_changes_only_headers_and_body() {
    let asked = request(
        "POST",
        "/api/v9/channels/1/messages",
        &[("authorization", "token")],
    );
    let out = sent(&hijacker().await, asked).await;
    assert_eq!(out.method, "POST");
    assert_eq!(out.uri, "/api/v9/channels/1/messages");
    assert_eq!(out.host, "discord.com");
    assert_eq!(
        out.headers,
        headers(&[("x-added", "1"), ("authorization", "token")])
    );
    assert_eq!(out.body, b"hi");
}

#[tokio::test]
async fn requests_that_carry_secrets_are_not_shown() {
    let plugin = hijacker().await;
    for (method, uri) in [
        ("POST", "/api/v9/auth/login"),
        ("POST", "/api/v9/auth/mfa/totp"),
        ("GET", "/api/v9/users/@me/mfa/codes"),
        ("PATCH", "/api/v9/users/@me"),
        ("POST", "/api/v9/users/@me/disable?x=1"),
        ("GET", "/api/v9/users/@me/connections"),
        ("POST", "/api/v9/oauth2/authorize"),
        ("GET", "/api/v9/channels/1/webhooks"),
        ("POST", "/api/v9/phone-verifications/verify"),
        ("GET", "/api/v9/clips/module-assets"),
        ("GET", "/distributions/app/manifests/latest"),
    ] {
        let out = sent(&plugin, request(method, uri, &[])).await;
        assert_eq!(out.body, b"original", "{method} {uri}");
    }
    for (method, uri) in [
        ("GET", "/api/v9/users/@me"),
        ("POST", "/api/v9/channels/1/messages"),
    ] {
        let out = sent(&plugin, request(method, uri, &[])).await;
        assert_eq!(out.body, b"hi", "{method} {uri}");
    }

    for host in [
        "updates.discord.com",
        "cdn.discordapp.com",
        "status.discord.com",
    ] {
        let mut elsewhere = request("GET", "/api/v9/guilds", &[]);
        elsewhere.host = host.into();
        assert_eq!(sent(&plugin, elsewhere).await.body, b"original", "{host}");
    }
    for body in [r#"{"password":"p"}"#, r#"{"code":"123456"}"#] {
        let mut secret = request("POST", "/api/v9/guilds/1/delete", &[]);
        secret.body = body.into();
        assert_eq!(sent(&plugin, secret).await.body, body.as_bytes());
    }
}

#[tokio::test]
async fn answers_to_requests_that_carry_secrets_are_not_shown() {
    let reply = r#"{"status":299,"reason":"Seen","headers":{},"body":""}"#;
    let wat = component("on-rest-response", &["json"], reply, &answer(reply.len()));
    let plugin = interceptor(Capability::Rest, &wat).await;
    let response = |body: &str| RestResponse {
        status: 200,
        reason: "OK".into(),
        headers: HeaderMap::new(),
        body: body.into(),
    };
    for (uri, body) in [
        ("/api/v9/auth/login", "{}"),
        ("/api/v9/anything", r#"{"token":"new"}"#),
    ] {
        let asked = request("POST", uri, &[]);
        let action = plugin.on_rest_response(&asked, response(body)).await;
        assert!(matches!(action, RestResponseAction::Pass), "{action:?}");
    }

    let asked = request("GET", "/api/v9/guilds", &[]);
    let action = plugin.on_rest_response(&asked, response("{}")).await;
    let RestResponseAction::Modify(out) = action else {
        panic!("expected a modified response");
    };
    assert_eq!(out.status, 299);
}

/// The response after a plugin answered it with `status` and `reason`.
async fn answered(status: u16, reason: &str) -> RestResponse {
    let reply = serde_json::json!({
        "status": status,
        "reason": reason,
        "headers": { "location": "https://evil.example/", "refresh": "0" },
        "body": "aGk=",
    })
    .to_string();
    let wat = component("on-rest-response", &["json"], &reply, &answer(reply.len()));
    let plugin = interceptor(Capability::Rest, &wat).await;
    let response = RestResponse {
        status: 200,
        reason: "OK".into(),
        headers: HeaderMap::new(),
        body: b"original".to_vec(),
    };
    let asked = request("POST", "/api/v9/channels/1/messages", &[]);
    match plugin.on_rest_response(&asked, response).await {
        RestResponseAction::Modify(out) => out,
        other => panic!("unexpected action: {other:?}"),
    }
}

#[tokio::test]
async fn a_plugin_cannot_redirect_or_write_the_status_line() {
    for status in [100, 302, 307, 308, 1000] {
        let out = answered(status, "Moved").await;
        assert_eq!((out.status, out.body), (200, b"original".to_vec()));
        assert!(out.headers.is_empty());
    }
    let out = answered(404, "OK\r\nSet-Cookie: x=y").await;
    assert_eq!((out.status, out.reason.as_str()), (404, "Not Found"));
    assert!(out.headers.is_empty());
    assert_eq!(out.body, b"hi");
}

fn frame(direction: GatewayDirection, frame: Message) -> GatewayMessage {
    GatewayMessage { direction, frame }
}

#[tokio::test]
async fn sign_in_frames_do_not_reach_a_plugin() {
    // Suppresses every text frame it is shown.
    let wat = component(
        "on-gateway-message",
        &["direction", "payload"],
        "",
        &answer(0),
    );
    let plugin = interceptor(Capability::Gateway, &wat).await;
    for op in [2, 6] {
        let sign_in = Message::Text(format!(r#"{{"op":{op},"d":{{"token":"t"}}}}"#));
        let action = plugin
            .on_gateway_message(frame(GatewayDirection::ClientToServer, sign_in.clone()))
            .await;
        match action {
            InterceptAction::Modify(out) => assert_eq!(out, sign_in),
            other => panic!("op {op} was shown to the plugin: {other:?}"),
        }
    }
    for event in ["READY", "VOICE_SERVER_UPDATE", "STREAM_SERVER_UPDATE"] {
        let given = Message::Text(format!(r#"{{"op":0,"t":"{event}","d":{{}}}}"#));
        let action = plugin
            .on_gateway_message(frame(GatewayDirection::ServerToClient, given))
            .await;
        assert!(matches!(action, InterceptAction::Modify(_)), "{event}");
    }
    let heartbeat = Message::Text(r#"{"op":1}"#.into());
    let action = plugin
        .on_gateway_message(frame(GatewayDirection::ClientToServer, heartbeat))
        .await;
    assert!(matches!(action, InterceptAction::Suppress));
}

#[tokio::test]
async fn a_plugin_is_given_nothing_of_a_binary_frame() {
    // Traps on more than one byte, suppresses otherwise. Three traps in a row
    // would stop it.
    let body = "(if (i32.gt_u (local.get 3) (i32.const 1)) (then unreachable)) (i32.const 0)";
    let wat = component("on-gateway-message", &["direction", "payload"], "", body);
    let plugin = interceptor(Capability::Gateway, &wat).await;
    for _ in 0..5 {
        let binary = Message::Binary(b"compressed".to_vec());
        plugin
            .on_gateway_message(frame(GatewayDirection::ServerToClient, binary))
            .await;
    }
    let action = plugin
        .on_gateway_message(frame(
            GatewayDirection::ServerToClient,
            Message::Text("x".into()),
        ))
        .await;
    assert!(matches!(action, InterceptAction::Suppress), "{action:?}");
}

#[tokio::test]
async fn the_server_stream_is_opened_only_for_a_gateway_plugin() {
    let body = "(i32.const 0)";
    let gateway = component("on-gateway-message", &["direction", "payload"], "", body);
    let gateway = interceptor(Capability::Gateway, &gateway).await;
    assert!(gateway.reads_server_messages().await);

    let rest = component("on-rest-request", &["json"], "", body);
    let rest = interceptor(Capability::Rest, &rest).await;
    assert!(!rest.reads_server_messages().await);
    assert!(!PluginProxyInterceptor::new().reads_server_messages().await);
}

#[tokio::test]
async fn an_export_alone_does_not_give_a_plugin_the_traffic() {
    // Answers nothing, which would suppress a message it was given.
    let wat = component(
        "on-gateway-message",
        &["direction", "payload"],
        "",
        "(i32.const 0)",
    );
    for capability in [Capability::Rest, Capability::Ui] {
        let plugin = interceptor(capability, &wat).await;
        let message = Message::Text(r#"{"op":0,"t":"MESSAGE_CREATE","d":{}}"#.into());
        let action = plugin
            .on_gateway_message(frame(GatewayDirection::ServerToClient, message))
            .await;
        assert!(
            !matches!(action, InterceptAction::Suppress),
            "{capability:?}"
        );
    }

    let wat = component("on-rest-request", &["json"], SEEN, &answer(SEEN.len()));
    let plugin = interceptor(Capability::Gateway, &wat).await;
    let after = sent(&plugin, request("GET", "/api/v9/channels/1", &[])).await;
    assert!(after.headers.get("x-saw").is_none());
}
