//! The bundled message editor, run through the proxy interceptor.
//!
//! Needs the built component:
//! `DEXCORD_MESSAGE_EDITOR=<path> cargo test -- --ignored message_editor`

use dexplugin::manifest::{LoadedPlugin, PluginManifest};
use dexplugin::runtime::PluginRuntime;
use dexproxy::{PluginProxyInterceptor, ProxyInterceptor, RestRequest, RestRequestAction};
use std::collections::HashMap;
use std::path::PathBuf;

/// The body that leaves the proxy for this request.
async fn sent(method: &str, uri: &str, rules: &str, body: &str) -> String {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dexcord-message-editor");
    let plugin = LoadedPlugin {
        manifest: PluginManifest::load_from_dir(&dir).unwrap(),
        path: dir,
        code: std::fs::read(std::env::var("DEXCORD_MESSAGE_EDITOR").unwrap()).unwrap(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let settings = HashMap::from([("rules".to_string(), rules.to_string())]);
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(
        PluginRuntime::new()
            .unwrap()
            .instantiate_with_settings(&plugin, settings)
            .await
            .unwrap(),
    );
    let request = RestRequest {
        method: method.into(),
        uri: uri.into(),
        host: "discord.com".into(),
        headers: http::HeaderMap::new(),
        body: body.as_bytes().to_vec(),
    };
    let sent = match interceptor.on_rest_request(request).await {
        RestRequestAction::Modify(request) => request.body,
        RestRequestAction::Pass => body.as_bytes().to_vec(),
        other => panic!("unexpected action: {other:?}"),
    };
    String::from_utf8(sent).unwrap()
}

#[tokio::test]
#[ignore = "needs DEXCORD_MESSAGE_EDITOR"]
async fn message_editor_rewrites_only_messages_being_written() {
    const RULES: &str = "brb => be right back\nbroken line\n => ignored";
    const BODY: &str = r#"{"content":"brb","nonce":"1"}"#;
    const EDITED: &str = r#"{"content":"be right back","nonce":"1"}"#;

    let send = "/api/v9/channels/1/messages";
    assert_eq!(sent("POST", send, RULES, BODY).await, EDITED);
    let edit = "/api/v9/channels/1/messages/2";
    assert_eq!(sent("PATCH", edit, RULES, BODY).await, EDITED);
    for (method, uri) in [
        ("GET", send),
        ("POST", "/api/v9/channels/1/typing"),
        ("POST", "/api/v9/channels/1/messages/2/ack"),
        ("POST", "/api/v9/users/@me"),
    ] {
        assert_eq!(sent(method, uri, RULES, BODY).await, BODY, "{method} {uri}");
    }
    // A rule that would grow the message past Discord's limit is not applied.
    let huge = format!("brb => {}", "x".repeat(5000));
    assert_eq!(sent("POST", send, &huge, BODY).await, BODY);
}
