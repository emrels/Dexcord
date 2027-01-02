//! What was in a message that is deleted or edited. The `script_` tests need
//! the built engine (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::script_plugins::{manifest, PassesOn};
use dexplugin::history::{SharedHistory, MAX_MESSAGES};
use dexplugin::runtime::{PluginRuntime, RuntimeOptions};
use dexplugin::LoadedPlugin;
use dexproxy::{
    GatewayDirection, GatewayMessage, InterceptAction, PluginProxyInterceptor, ProxyInterceptor,
    RestRequest, RestResponse,
};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

fn message(id: &str, content: &str) -> Value {
    json!({
        "id": id,
        "channel_id": "1",
        "content": content,
        "author": { "id": "2", "username": "ada" },
    })
}

fn frame(kind: &str, data: Value) -> String {
    json!({ "op": 0, "t": kind, "s": 1, "d": data }).to_string()
}

fn content(history: &SharedHistory, id: &str) -> Option<String> {
    let known = history.get(id)?;
    known["content"].as_str().map(str::to_string)
}

fn wanted() -> SharedHistory {
    let history = SharedHistory::default();
    history.set_wanted(true);
    history
}

#[test]
fn nothing_is_kept_while_no_plugin_reads() {
    let history = SharedHistory::default();
    history.apply(&frame("MESSAGE_CREATE", message("5", "hi")));
    history.take_history(json!([message("6", "hi")]).to_string().as_bytes());
    assert_eq!(content(&history, "5"), None);
    assert_eq!(content(&history, "6"), None);

    history.set_wanted(true);
    history.apply(&frame("MESSAGE_CREATE", message("5", "hi")));
    assert_eq!(content(&history, "5").as_deref(), Some("hi"));
    history.set_wanted(false);
    history.set_wanted(true);
    assert_eq!(content(&history, "5"), None);
}

#[test]
fn the_history_follows_what_the_server_says_of_a_message() {
    let history = wanted();
    let listed = json!([message("6", "second"), message("5", "first")]);
    history.take_history(listed.to_string().as_bytes());
    assert_eq!(content(&history, "5").as_deref(), Some("first"));

    history.apply(&frame("MESSAGE_UPDATE", message("5", "edited")));
    assert_eq!(content(&history, "5").as_deref(), Some("edited"));
    // A change that names neither says nothing of them.
    history.apply(&frame(
        "MESSAGE_UPDATE",
        json!({ "id": "5", "channel_id": "1", "pinned": true }),
    ));
    assert_eq!(content(&history, "5").as_deref(), Some("edited"));

    history.apply(&frame("MESSAGE_DELETE", json!({ "id": "5" })));
    assert_eq!(content(&history, "5"), None);
    history.apply(&frame("MESSAGE_DELETE_BULK", json!({ "ids": ["6"] })));
    assert_eq!(content(&history, "6"), None);

    // What is not a history is left alone.
    history.take_history(br#"{"message":"Missing Access","code":50001}"#);
}

#[test]
fn only_the_latest_are_remembered() {
    let history = wanted();
    for id in 0..=MAX_MESSAGES {
        history.apply(&frame("MESSAGE_CREATE", message(&id.to_string(), "x")));
    }
    assert_eq!(content(&history, "0"), None);
    assert_eq!(content(&history, "1").as_deref(), Some("x"));

    let long = "y".repeat(16 << 10);
    for id in 0..300 {
        history.apply(&frame("MESSAGE_CREATE", message(&format!("9{id}"), &long)));
    }
    assert_eq!(content(&history, "90"), None);
    assert_eq!(content(&history, "9299"), Some(long));
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_is_told_what_a_message_said_before() {
    let history = wanted();
    let source = r#"export default (dx) => {
        dx.on("messageUpdate", (e) => dx.log.info(JSON.stringify([e.before ?? null])));
        dx.on("messageDelete", (e) => dx.log.info(JSON.stringify([e.message ?? null])));
    };"#;
    let plugin = LoadedPlugin {
        manifest: manifest(r#""messages.read""#, "").unwrap(),
        path: std::env::temp_dir(),
        code: source.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let options = RuntimeOptions {
        for_author: true,
        history: history.clone(),
        ..RuntimeOptions::default()
    };
    let runtime = PluginRuntime::with_options(options).unwrap();
    let mut plugin = runtime.instantiate(&plugin).await.unwrap();

    let listed = json!([message("5", "first")]);
    history.take_history(listed.to_string().as_bytes());
    let mut edit = message("5", "edited");
    edit["edited_timestamp"] = json!("2027-01-02T00:00:00Z");
    edit["guild_id"] = json!("7");
    let update = frame("MESSAGE_UPDATE", edit);
    plugin.on_gateway_message("s2c", &update).await.unwrap();
    history.apply(&update);
    let delete = frame(
        "MESSAGE_DELETE",
        json!({ "id": "5", "channel_id": "1", "guild_id": "7" }),
    );
    plugin.on_gateway_message("s2c", &delete).await.unwrap();
    let unknown = frame("MESSAGE_DELETE", json!({ "id": "6", "channel_id": "1" }));
    plugin.on_gateway_message("s2c", &unknown).await.unwrap();

    let told: Vec<Value> = (plugin.kept_log().iter())
        .map(|line| serde_json::from_str(&line[line.find('[').unwrap()..]).unwrap())
        .collect();
    assert_eq!(told[0][0]["content"], "first");
    assert_eq!(told[0][0]["guildId"], "7");
    assert_eq!(told[1][0]["content"], "edited");
    assert_eq!(told[1][0]["author"]["name"], "ada");
    assert_eq!(told[2][0], Value::Null);
}

/// Keeps a deletion only of a message it is told said `keep me`.
const KEEPS_BY_CONTENT: &str = r#"export default (dx) => {
    dx.on("messageDelete", (e) => { if (e.message?.content === "keep me") e.keep(); });
};"#;

async fn from_server(running: &PluginProxyInterceptor, frame: String) -> bool {
    let sent = running
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: Message::Text(frame.into()),
        })
        .await;
    !matches!(sent, InterceptAction::Suppress)
}

async fn history_answer(running: &PluginProxyInterceptor, uri: &str, body: Value) {
    let request = RestRequest {
        method: "GET".to_string(),
        uri: uri.to_string(),
        host: "discord.com".to_string(),
        headers: Default::default(),
        body: Vec::new(),
    };
    let answer = RestResponse {
        status: 200,
        reason: "OK".to_string(),
        headers: Default::default(),
        body: body.to_string().into_bytes(),
    };
    running.on_rest_response(&request, answer).await;
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_messages_are_held_only_while_someone_listens_for_their_past() {
    let plugin = |code: &str| LoadedPlugin {
        manifest: manifest(r#""messages.read""#, "").unwrap(),
        path: std::env::temp_dir(),
        code: code.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let new_only = plugin(r#"export default (dx) => dx.on("messageCreate", () => {});"#);
    let edits = plugin(r#"export default (dx) => dx.on("messageUpdate", () => {});"#);
    let running = PluginProxyInterceptor::from_plugins(vec![(new_only, Default::default())])
        .await
        .unwrap();
    let live = || frame("MESSAGE_CREATE", message("5", "hi"));
    from_server(&running, live()).await;
    assert_eq!(content(&running.history(), "5"), None);

    running
        .sync(vec![(edits, Default::default())])
        .await
        .unwrap();
    from_server(&running, live()).await;
    assert_eq!(content(&running.history(), "5").as_deref(), Some("hi"));

    running.sync(Vec::new()).await.unwrap();
    assert_eq!(content(&running.history(), "5"), None);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_knows_live_and_loaded_messages_through_the_proxy() {
    let plugin = LoadedPlugin {
        manifest: manifest(r#""messages""#, "").unwrap(),
        path: std::env::temp_dir(),
        code: KEEPS_BY_CONTENT.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let running = PluginProxyInterceptor::from_plugins(vec![(plugin, Default::default())])
        .await
        .unwrap();
    let delete = |id: &str| frame("MESSAGE_DELETE", json!({ "id": id, "channel_id": "1" }));

    let live = frame("MESSAGE_CREATE", message("5", "keep me"));
    assert!(from_server(&running, live).await);
    assert!(!from_server(&running, delete("5")).await);

    let uri = "/api/v9/channels/1/messages?limit=50";
    history_answer(&running, uri, json!([message("6", "keep me")])).await;
    assert!(!from_server(&running, delete("6")).await);

    // Only a channel's history is read.
    let uri = "/api/v9/channels/1/pins";
    history_answer(&running, uri, json!([message("7", "keep me")])).await;
    assert!(from_server(&running, delete("7")).await);
}
