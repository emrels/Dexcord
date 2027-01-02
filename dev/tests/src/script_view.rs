//! What a plugin makes of how messages look, and what is saved when such a
//! message is edited. The `script_` tests need the built engine
//! (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::script_plugins::manifest;
use dexplugin::permission::{sees_messages, Permission};
use dexplugin::LoadedPlugin;
use dexproxy::{
    GatewayDirection, GatewayMessage, InterceptAction, PluginProxyInterceptor, ProxyInterceptor,
    RestRequest, RestRequestAction, RestResponse, RestResponseAction,
};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

const HIDDEN: &str = "*Hidden by a plugin*";

fn message(id: &str, content: &str) -> Value {
    json!({
        "id": id,
        "channel_id": "1",
        "content": content,
        "author": { "id": "2", "username": "ada" },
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

/// Does to a message what its content asks for.
const ASKED: &str = r#"export default (dx) => {
    dx.on("messageView", (view) => {
        const asked = view.content;
        if (asked.includes("boom")) {
            view.content = "never shown";
            throw new Error("no");
        }
        if (asked.includes("hide me")) view.hide();
        if (asked.includes("quiet")) view.hideEmbeds();
        if (asked.includes("shout")) view.content = asked.toUpperCase();
        if (asked.includes("wrap")) view.content = `||${asked}||`;
        if (asked.includes("tag")) view.content = `${asked} [seen]`;
        if (asked.includes("colour")) view.content = asked.replace("colour", "color");
        if (asked.includes("files")) {
            view.attachments[0].spoiler = true;
            view.attachments[1].spoiler = false;
        }
        if (asked.includes("drop")) view.attachments[0].hide();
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

async fn running_with(permissions: &str, code: &str) -> PluginProxyInterceptor {
    PluginProxyInterceptor::from_plugins(vec![(plugin(permissions, code), Default::default())])
        .await
        .unwrap()
}

async fn running() -> PluginProxyInterceptor {
    running_with(r#""view.messages""#, ASKED).await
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

/// What the client is given as the message of a new or changed one.
async fn shown(running: &PluginProxyInterceptor, kind: &str, data: Value) -> Value {
    from_server(running, frame(kind, data)).await.unwrap()["d"].take()
}

fn request(method: &str, uri: &str, body: Vec<u8>) -> RestRequest {
    RestRequest {
        method: method.to_string(),
        uri: uri.to_string(),
        host: "discord.com".to_string(),
        headers: Default::default(),
        body,
    }
}

async fn answered(running: &PluginProxyInterceptor, asked: RestRequest, body: Value) -> Value {
    let answer = RestResponse {
        status: 200,
        reason: "OK".to_string(),
        headers: Default::default(),
        body: body.to_string().into_bytes(),
    };
    match running.on_rest_response(&asked, answer).await {
        RestResponseAction::Modify(changed) => serde_json::from_slice(&changed.body).unwrap(),
        _ => body,
    }
}

async fn history(running: &PluginProxyInterceptor, page: Value) -> Value {
    let uri = "/api/v9/channels/1/messages?limit=50";
    answered(running, request("GET", uri, Vec::new()), page).await
}

/// What the server is sent when the client saves an edit of `id`; `None` where
/// the edit is stopped.
async fn saved(running: &PluginProxyInterceptor, id: &str, body: Value) -> Option<Value> {
    let uri = format!("/api/v9/channels/1/messages/{id}");
    let asked = request("PATCH", &uri, body.to_string().into_bytes());
    match running.on_rest_request(asked).await {
        RestRequestAction::Modify(sent) => Some(serde_json::from_slice(&sent.body).unwrap()),
        RestRequestAction::Pass => Some(body),
        _ => None,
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

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_changes_how_messages_arrive() {
    let running = running().await;
    let frame_sent = frame("MESSAGE_CREATE", message("5", "shout quiet"));
    let given = from_server(&running, frame_sent).await.unwrap();
    assert_eq!(given["d"]["content"], "SHOUT QUIET");
    assert_eq!(given["d"]["embeds"], json!([]));
    assert_eq!(given["s"], 1);

    let given = shown(&running, "MESSAGE_UPDATE", message("5", "files")).await;
    let files = &given["attachments"];
    assert_eq!(files[0]["filename"], "SPOILER_one.png");
    assert_eq!(files[0]["flags"], 8);
    assert_eq!(files[1]["filename"], "two.png");
    assert_eq!(files[1]["flags"], 0);

    let given = shown(&running, "MESSAGE_CREATE", message("6", "drop")).await;
    assert_eq!(given["attachments"].as_array().unwrap().len(), 1);
    assert_eq!(given["attachments"][0]["id"], "b");

    // A quoted message is changed with the reply that quotes it.
    let mut reply = message("7", "reply");
    reply["referenced_message"] = message("5", "shout");
    let given = shown(&running, "MESSAGE_CREATE", reply).await;
    assert_eq!(given["referenced_message"]["content"], "SHOUT");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_leaves_an_update_of_a_part_alone() {
    let code = r#"export default (dx) => {
        dx.on("messageView", (view) => { view.content = "x" + view.content; });
    };"#;
    let running = running_with(r#""view.messages""#, code).await;
    let part = json!({ "id": "5", "channel_id": "1", "author": { "id": "2" }, "embeds": [] });
    assert_eq!(shown(&running, "MESSAGE_UPDATE", part.clone()).await, part);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_edit_saves_the_original_where_the_user_changed_nothing() {
    let running = running().await;
    // What the message says, what the user saves, and what reaches the server.
    let edits = [
        ("shout hi there", "SHOUT HI THERE", "shout hi there"),
        ("tag hi", "tag hi [seen]", "tag hi"),
        ("tag hi", "tag hi [seen] more", "tag hi more"),
        ("tag hi", "oh tag hi [seen]", "oh tag hi"),
        ("wrap me", "||wrap me|| too", "wrap me too"),
        ("shout hi there", "SHOUT HI THERE now", "shout hi there now"),
        // Where the user changed what had been changed, theirs stands.
        ("shout hi there", "SHOUT HI friend", "shout hi friend"),
        ("my colour is red", "my color is blue", "my colour is blue"),
        ("my colour is red", "my grey is red", "my grey is red"),
        ("tag hi", "something else", "something else"),
        // Put back by hand.
        ("shout hi", "shout hi", "shout hi"),
        // Writing without spaces between words.
        ("wrap 我喜欢你", "||wrap 我喜欢你||啊", "wrap 我喜欢你啊"),
        (
            "colour 我喜欢你 colour",
            "color 我喜欢你 colour啊",
            "colour 我喜欢你 colour啊",
        ),
        // Written anew, it is taken as typed.
        (
            "hide me at noon",
            "this was a test ok",
            "this was a test ok",
        ),
        // Typed back what had been taken out.
        ("my colour is red", "my colour is red!", "my colour is red!"),
    ];
    for (number, (original, typed, kept)) in edits.into_iter().enumerate() {
        let id = (100 + number).to_string();
        shown(&running, "MESSAGE_UPDATE", message(&id, original)).await;
        let sent = saved(&running, &id, json!({ "content": typed })).await;
        assert_eq!(
            sent.unwrap()["content"],
            kept,
            "{original} saved as {typed}"
        );
    }
    // A message shown as it is goes as the user typed it.
    let sent = saved(&running, "999", json!({ "content": "[seen]" })).await;
    assert_eq!(sent.unwrap()["content"], "[seen]");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_edit_keeps_the_files_that_were_not_shown() {
    let running = running().await;
    shown(&running, "MESSAGE_CREATE", message("5", "drop files")).await;
    let typed = json!({ "attachments": [{ "id": "b", "filename": "two.png" }] });
    let sent = saved(&running, "5", typed).await.unwrap();
    // In its old place.
    assert_eq!(
        sent["attachments"],
        json!([{ "id": "a" }, { "id": "b", "filename": "SPOILER_two.png" }])
    );

    // What cannot be read might hold the shown text, so it is not saved.
    let uri = "/api/v9/channels/1/messages/5";
    let asked = request("PATCH", uri, b"--form".to_vec());
    assert!(matches!(
        running.on_rest_request(asked).await,
        RestRequestAction::Respond(_)
    ));
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_edit_is_undone_also_after_the_plugin_is_gone() {
    let running = running().await;
    shown(&running, "MESSAGE_CREATE", message("5", "shout")).await;
    running.sync(Vec::new()).await.unwrap();
    let sent = saved(&running, "5", json!({ "content": "SHOUT" })).await;
    assert_eq!(sent.unwrap()["content"], "shout");

    // Still followed, so that a new connection is read for it.
    assert!(running.reads_server_messages().await);

    // Given as it is again, an edit box opened before still saves the original,
    // and one opened now saves what is typed.
    history(&running, json!([message("5", "shout")])).await;
    for (typed, kept) in [("SHOUT", "shout"), ("shout now", "shout now")] {
        let sent = saved(&running, "5", json!({ "content": typed })).await;
        assert_eq!(sent.unwrap()["content"], kept);
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_quote_does_not_take_the_place_of_the_message() {
    let code = r#"export default (dx) => {
        dx.on("messageView", (view) => {
            if (view.content !== "reply") view.content = `${view.guildId ?? "dm"}: ${view.content}`;
        });
    };"#;
    let running = running_with(r#""view.messages""#, code).await;
    let mut sent = message("5", "hi");
    sent["guild_id"] = json!("7");
    shown(&running, "MESSAGE_CREATE", sent).await;
    // The quoted copy names no server, and so is shown otherwise.
    let mut reply = message("6", "reply");
    reply["referenced_message"] = message("5", "hi");
    shown(&running, "MESSAGE_CREATE", reply).await;

    for (typed, kept) in [("7: hi", "hi"), ("7: hi there", "hi there")] {
        let sent = saved(&running, "5", json!({ "content": typed })).await;
        assert_eq!(sent.unwrap()["content"], kept);
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_edit_puts_back_how_a_file_was_marked() {
    let running = running().await;
    shown(&running, "MESSAGE_CREATE", message("5", "files")).await;
    let typed = json!({ "attachments": [
        { "id": "a", "filename": "SPOILER_one.png", "flags": 8, "is_spoiler": true },
        { "id": "b" },
    ] });
    let sent = saved(&running, "5", typed).await.unwrap();
    assert_eq!(
        sent["attachments"][0],
        json!({ "id": "a", "filename": "one.png", "flags": 0, "is_spoiler": false })
    );
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_shows_the_answer_to_a_send_the_same_way() {
    let running = running().await;
    let uri = "/api/v9/channels/1/messages";
    let send = |content: &str, mark: &str| {
        let body = json!({ "content": content, "nonce": mark });
        request("POST", uri, body.to_string().into_bytes())
    };
    running.on_rest_request(send("hide me", "42")).await;
    let mut own = message("5", "hide me");
    own["nonce"] = json!("42");
    // The client shows it already: it is emptied, not left out.
    let given = shown(&running, "MESSAGE_CREATE", own).await;
    assert_eq!(given["content"], HIDDEN);

    let given = answered(&running, send("shout", "43"), message("6", "shout")).await;
    assert_eq!(given["content"], "SHOUT");
    let sent = saved(&running, "6", json!({ "content": "SHOUT" })).await;
    assert_eq!(sent.unwrap()["content"], "shout");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_hides_messages() {
    let running = running().await;
    let created = frame("MESSAGE_CREATE", message("5", "hide me"));
    assert_eq!(from_server(&running, created).await, None);

    // One the client may already have is left with nothing in it.
    let given = shown(&running, "MESSAGE_UPDATE", message("5", "hide me")).await;
    assert_eq!(given["content"], HIDDEN);
    assert_eq!(given["attachments"], json!([]));
    assert_eq!(given["embeds"], json!([]));

    let mut reply = message("30", "reply");
    reply["referenced_message"] = message("10", "hide me");
    let page = json!([reply, message("20", "hide me"), message("10", "hide me")]);
    let given = history(&running, page).await;
    // None is left out: the client asked for this many.
    let seen: Vec<(&str, &str)> = (given.as_array().unwrap().iter())
        .map(|message| {
            let text = |field: &str| message[field].as_str().unwrap();
            (text("id"), text("content"))
        })
        .collect();
    assert_eq!(seen, [("30", "reply"), ("20", HIDDEN), ("10", HIDDEN)]);
    assert_eq!(given[0]["referenced_message"]["content"], HIDDEN);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_handler_that_throws_changes_nothing() {
    let running = running().await;
    let page = json!([message("6", "boom"), message("5", "shout")]);
    let given = history(&running, page.clone()).await;
    assert_eq!(given[0], page[0]);
    assert_eq!(given[1]["content"], "SHOUT");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_is_of_what_is_shown_and_not_of_what_plugins_are_told() {
    let code = r#"export default (dx) => {
        dx.on("messageView", (view) => { view.content = "changed"; });
        dx.on("messageDelete", (e) => { if (e.message?.content === "as sent") e.keep(); });
    };"#;
    let running = running_with(r#""view.messages", "messages""#, code).await;
    let given = history(&running, json!([message("5", "as sent")])).await;
    assert_eq!(given[0]["content"], "changed");
    let delete = frame("MESSAGE_DELETE", json!({ "id": "5", "channel_id": "1" }));
    assert_eq!(from_server(&running, delete).await, None);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_change_kept_by_the_client_is_not_saved_after_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("changed-messages");
    let start = |code: &'static str| {
        let file = file.clone();
        async move {
            let running = PluginProxyInterceptor::new().noting_changes_in(file);
            let wanted = vec![(plugin(r#""view.messages""#, code), Default::default())];
            running.sync(wanted).await.unwrap();
            running
        }
    };
    let quiet = "export default () => {};";

    let running = start(ASKED).await;
    history(
        &running,
        json!([message("5", "shout"), message("6", "as is")]),
    )
    .await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "5\n");

    // Started again: the client may show what it was given from its own disk.
    let running = start(quiet).await;
    for typed in [json!({ "content": "SHOUT" }), json!({ "attachments": [] })] {
        assert_eq!(saved(&running, "5", typed).await, None);
    }
    // What cannot carry the change goes through, as do other messages.
    assert!(saved(&running, "5", json!({ "flags": 4 })).await.is_some());
    assert!(saved(&running, "6", json!({ "content": "new" }))
        .await
        .is_some());

    // A quote of it is not the message itself, however it is shown.
    let running = start(ASKED).await;
    let mut reply = message("7", "reply");
    reply["referenced_message"] = message("5", "shout");
    history(&running, json!([reply])).await;
    assert_eq!(
        saved(&running, "5", json!({ "content": "SHOUT" })).await,
        None
    );
    let running = start(quiet).await;

    // Loaded again, it is shown as it is and saved as typed.
    history(&running, json!([message("5", "shout")])).await;
    let sent = saved(&running, "5", json!({ "content": "new" })).await;
    assert_eq!(sent.unwrap()["content"], "new");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_changes_nothing_that_cannot_be_noted() {
    let folder = tempfile::tempdir().unwrap();
    // A folder where the file should be.
    let running = PluginProxyInterceptor::new().noting_changes_in(folder.path().into());
    let wanted = vec![(plugin(r#""view.messages""#, ASKED), Default::default())];
    running.sync(wanted).await.unwrap();

    let mut reply = message("7", "reply");
    reply["referenced_message"] = message("5", "shout");
    let page = json!([reply, message("6", "shout")]);
    assert_eq!(history(&running, page.clone()).await, page);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_view_note_cut_short_does_not_run_into_the_next() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("changed-messages");
    std::fs::write(&file, "8\n12").unwrap();
    let running = PluginProxyInterceptor::new().noting_changes_in(file.clone());
    let wanted = vec![(plugin(r#""view.messages""#, ASKED), Default::default())];
    running.sync(wanted).await.unwrap();

    history(&running, json!([message("5", "shout")])).await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "8\n12\n5\n");
}
