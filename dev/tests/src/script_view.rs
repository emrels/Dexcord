//! What a plugin makes of how messages look. The `script_` tests need the
//! built engine (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::script_plugins::manifest;
use dexplugin::permission::{sees_messages, Permission};
use dexplugin::LoadedPlugin;
use dexproxy::{
    GatewayDirection, GatewayMessage, InterceptAction, PluginProxyInterceptor, ProxyInterceptor,
    RestRequest, RestResponse, RestResponseAction,
};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

const OWN: &str = "100";

fn message(id: &str, author: &str, content: &str) -> Value {
    json!({
        "id": id,
        "channel_id": "1",
        "content": content,
        "author": { "id": author, "username": "ada" },
        "attachments": [
            { "id": "a", "filename": "one.png", "flags": 0 },
            { "id": "b", "filename": "SPOILER_two.png" },
        ],
        "embeds": [{ "url": "https://example.com" }],
    })
}

fn frame(kind: &str, data: Value) -> String {
    json!({ "op": 0, "t": kind, "s": 1, "d": data }).to_string()
}

fn ready() -> String {
    frame("READY", json!({ "user": { "id": OWN } }))
}

/// Does to a message what its content asks for.
const ASKED: &str = r#"export default (dx) => {
    dx.on("messageView", (view) => {
        if (view.content.includes("boom")) {
            view.content = "never shown";
            throw new Error("no");
        }
        if (view.content.includes("hide me")) view.hide();
        if (view.content.includes("quiet")) view.hideEmbeds();
        if (view.content.includes("shout")) view.content = view.content.toUpperCase();
        if (view.content.includes("files")) {
            view.attachments[0].spoiler = true;
            view.attachments[1].spoiler = false;
        }
        if (view.content.includes("drop")) view.attachments[0].hide();
    });
};"#;

fn plugin(permissions: &str, code: &str) -> LoadedPlugin {
    LoadedPlugin {
        manifest: manifest(permissions, "").unwrap(),
        path: std::env::temp_dir(),
        code: code.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    }
}

async fn running(code: &str) -> PluginProxyInterceptor {
    let plugin = plugin(r#""view.messages""#, code);
    PluginProxyInterceptor::from_plugins(vec![(plugin, Default::default())])
        .await
        .unwrap()
}

async fn signed_in(code: &str) -> PluginProxyInterceptor {
    let running = running(code).await;
    from_server(&running, ready()).await;
    running
}

/// What the client is given for `frame`; `None` for nothing.
async fn from_server(running: &PluginProxyInterceptor, frame: String) -> Option<Value> {
    let sent = running
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: Message::Text(frame.clone().into()),
        })
        .await;
    match sent {
        InterceptAction::Suppress => None,
        InterceptAction::Modify(Message::Text(text)) => Some(serde_json::from_str(&text).unwrap()),
        _ => Some(serde_json::from_str(&frame).unwrap()),
    }
}

async fn history(running: &PluginProxyInterceptor, page: Value) -> Value {
    let request = RestRequest {
        method: "GET".to_string(),
        uri: "/api/v9/channels/1/messages?limit=50".to_string(),
        host: "discord.com".to_string(),
        headers: Default::default(),
        body: Vec::new(),
    };
    let answer = RestResponse {
        status: 200,
        reason: "OK".to_string(),
        headers: Default::default(),
        body: page.to_string().into_bytes(),
    };
    match running.on_rest_response(&request, answer).await {
        RestResponseAction::Modify(changed) => serde_json::from_slice(&changed.body).unwrap(),
        _ => page,
    }
}

#[test]
fn viewing_messages_counts_as_reading_them() {
    assert!(sees_messages(&[Permission::ViewMessages]));
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_needs_its_permission() {
    let code = r#"export default (dx) => { dx.on("messageView", () => {}); };"#;
    let running = running_with(r#""messages""#, code).await;
    assert!(running.plugin_names().is_empty());
}

async fn running_with(permissions: &str, code: &str) -> PluginProxyInterceptor {
    PluginProxyInterceptor::from_plugins(vec![(plugin(permissions, code), Default::default())])
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_changes_how_others_messages_arrive() {
    let running = signed_in(ASKED).await;
    let shown = from_server(
        &running,
        frame("MESSAGE_CREATE", message("5", "2", "shout quiet")),
    )
    .await
    .unwrap();
    assert_eq!(shown["d"]["content"], "SHOUT QUIET");
    assert_eq!(shown["d"]["embeds"], json!([]));
    assert_eq!(shown["s"], 1);

    let shown = from_server(
        &running,
        frame("MESSAGE_UPDATE", message("5", "2", "files")),
    )
    .await
    .unwrap();
    let files = &shown["d"]["attachments"];
    assert_eq!(files[0]["filename"], "SPOILER_one.png");
    assert_eq!(files[0]["flags"], 8);
    assert_eq!(files[1]["filename"], "two.png");
    assert_eq!(files[1]["flags"], 0);

    let shown = from_server(&running, frame("MESSAGE_CREATE", message("6", "2", "drop")))
        .await
        .unwrap();
    assert_eq!(shown["d"]["attachments"].as_array().unwrap().len(), 1);
    assert_eq!(shown["d"]["attachments"][0]["id"], "b");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_leaves_own_messages_alone_so_an_edit_keeps_the_original() {
    let running = signed_in(ASKED).await;
    let own = message("5", OWN, "shout hide me drop");
    for kind in ["MESSAGE_CREATE", "MESSAGE_UPDATE"] {
        let shown = from_server(&running, frame(kind, own.clone())).await;
        assert_eq!(shown.unwrap()["d"], own);
    }
    assert_eq!(history(&running, json!([own])).await, json!([own]));

    // Quoted in someone's reply, it stays too.
    let mut reply = message("7", "2", "shout");
    reply["referenced_message"] = own.clone();
    let shown = from_server(&running, frame("MESSAGE_CREATE", reply))
        .await
        .unwrap();
    assert_eq!(shown["d"]["referenced_message"], own);
    assert_eq!(shown["d"]["content"], "SHOUT");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_changes_nothing_while_the_user_is_not_known() {
    let running = running(ASKED).await;
    let sent = message("5", "2", "shout");
    let shown = from_server(&running, frame("MESSAGE_CREATE", sent.clone())).await;
    assert_eq!(shown.unwrap()["d"], sent);

    // A resumed session says nothing of the user: refused, once.
    assert!(running.take_sign_in_request());
    assert!(!running.take_sign_in_request());
    from_server(&running, ready()).await;
    assert!(!running.take_sign_in_request());
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_hides_messages() {
    let running = signed_in(ASKED).await;
    let created = frame("MESSAGE_CREATE", message("5", "2", "hide me"));
    assert_eq!(from_server(&running, created).await, None);

    // One the client may already have is left with nothing in it.
    let updated = frame("MESSAGE_UPDATE", message("5", "2", "hide me"));
    let shown = from_server(&running, updated).await.unwrap();
    assert_eq!(shown["d"]["content"], "*Hidden by a plugin*");
    assert_eq!(shown["d"]["attachments"], json!([]));
    assert_eq!(shown["d"]["embeds"], json!([]));

    let mut reply = message("30", "2", "reply");
    reply["referenced_message"] = message("10", "2", "hide me");
    let page = json!([
        reply,
        message("20", "2", "hide me"),
        message("10", "2", "hide me"),
    ]);
    let shown = history(&running, page).await;
    // The oldest stays, emptied: the client asks for what is older than it.
    let ids: Vec<&str> = (shown.as_array().unwrap().iter())
        .map(|message| message["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["30", "10"]);
    assert_eq!(shown[1]["content"], "*Hidden by a plugin*");
    assert_eq!(
        shown[0]["referenced_message"]["content"],
        "*Hidden by a plugin*"
    );
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_handler_that_throws_changes_nothing() {
    let running = signed_in(ASKED).await;
    let page = json!([message("6", "2", "boom"), message("5", "2", "shout")]);
    let shown = history(&running, page.clone()).await;
    assert_eq!(shown[0], page[0]);
    assert_eq!(shown[1]["content"], "SHOUT");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_is_of_what_is_shown_and_not_of_what_plugins_are_told() {
    let code = r#"export default (dx) => {
        dx.on("messageView", (view) => { view.content = "changed"; });
        dx.on("messageDelete", (e) => { if (e.message?.content === "as sent") e.keep(); });
    };"#;
    let running = running_with(r#""view.messages", "messages""#, code).await;
    from_server(&running, ready()).await;
    let shown = history(&running, json!([message("5", "2", "as sent")])).await;
    assert_eq!(shown[0]["content"], "changed");
    let delete = frame("MESSAGE_DELETE", json!({ "id": "5", "channel_id": "1" }));
    assert_eq!(from_server(&running, delete).await, None);
}
