//! What a plugin makes of the names people are shown by, and what is saved
//! when the client sends one of them back. The `script_` tests need the built
//! engine (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::dexproxy::{open_gateway, upstream_tls, Packer, Unpacker, TEST_TIMEOUT};
use crate::script_plugins::manifest;
use dexplugin::permission::{knows_private, Permission};
use dexplugin::LoadedPlugin;
use dexproxy::{
    BoxFuture, FullState, PluginProxyInterceptor, ProxyInterceptor, RestRequest, RestRequestAction,
    RestResponse, RestResponseAction,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio_tungstenite::tungstenite::Message;

/// Marks the names it may, and gives a nickname to who has none.
const MARKS: &str = r#"export default (dx) => {
    dx.on("userView", (user) => {
        if (user.username === "boom") {
            user.name = "never shown";
            throw new Error("no");
        }
        if (user.username !== "quiet") user.name = `DX ${user.name}`;
    });
    dx.on("memberView", (member) => {
        if (member.username === "quiet") return;
        if (member.username === "bare") member.nick = null;
        else member.nick = member.nick === null
            ? `${member.name} (${member.username})`
            : `DXN ${member.nick}`;
    });
};"#;

fn plugin(name: &str, permissions: &str, code: &str) -> LoadedPlugin {
    let mut manifest = manifest(permissions, "").unwrap();
    manifest.name = name.to_string();
    LoadedPlugin {
        manifest,
        path: std::env::temp_dir(),
        code: code.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    }
}

fn wanted(
    plugins: &[(&str, &str)],
) -> Vec<(LoadedPlugin, std::collections::HashMap<String, String>)> {
    (plugins.iter())
        .map(|(name, code)| (plugin(name, r#""view.users""#, code), Default::default()))
        .collect()
}

async fn running_with(code: &str) -> PluginProxyInterceptor {
    PluginProxyInterceptor::from_plugins(wanted(&[("names", code)]))
        .await
        .unwrap()
}

/// What the client is given as the `d` of a dispatch.
async fn given(running: &PluginProxyInterceptor, kind: &str, data: Value) -> Value {
    let sent = json!({ "op": 0, "t": kind, "s": 1, "d": data }).to_string();
    let shown = running.view_server_message(&sent).await;
    let mut frame: Value = serde_json::from_str(shown.as_deref().unwrap_or(&sent)).unwrap();
    assert_eq!(frame["t"], kind);
    frame["d"].take()
}

fn request(method: &str, uri: &str, body: &Value) -> RestRequest {
    RestRequest {
        method: method.to_string(),
        uri: uri.to_string(),
        host: "discord.com".to_string(),
        headers: Default::default(),
        body: body.to_string().into_bytes(),
    }
}

async fn answered(running: &PluginProxyInterceptor, uri: &str, body: Value) -> Value {
    let answer = RestResponse {
        status: 200,
        reason: "OK".to_string(),
        headers: Default::default(),
        body: body.to_string().into_bytes(),
    };
    let asked = request("GET", uri, &json!(null));
    match running.on_rest_response(&asked, answer).await {
        RestResponseAction::Modify(changed) => serde_json::from_slice(&changed.body).unwrap(),
        _ => body,
    }
}

/// What the server is sent when the client saves `body`.
async fn saved(running: &PluginProxyInterceptor, uri: &str, body: Value) -> Value {
    match running.on_rest_request(request("PATCH", uri, &body)).await {
        RestRequestAction::Modify(sent) => serde_json::from_slice(&sent.body).unwrap(),
        RestRequestAction::Pass => body,
        _ => panic!("the request was stopped"),
    }
}

fn user(id: &str, username: &str, name: Value) -> Value {
    json!({ "id": id, "username": username, "global_name": name })
}

fn member(user: &str, nick: Value) -> Value {
    json!({ "user_id": user, "roles": ["5"], "joined_at": "2020-01-01", "nick": nick })
}

fn ready() -> Value {
    let mut me = user("1", "me", json!("Me"));
    me["email"] = json!("me@example.com");
    json!({
        "user": me,
        "users": [
            user("2", "ada", json!("Ada")),
            user("3", "quiet", json!(null)),
            user("4", "bare", json!("Bare")),
        ],
        "guilds": [{ "id": "9", "joined_at": "2020-01-01", "roles": [{ "id": "5" }] }],
        "merged_members": [[
            member("2", json!("Countess")),
            member("1", json!(null)),
            member("3", json!("Still")),
            member("4", json!("Gone")),
        ]],
    })
}

/// Has one name read otherwise, as the names of plugins would.
struct Renames;

impl ProxyInterceptor for Renames {
    fn reads_server_messages(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }

    fn view_server_message<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move { text.contains("Ada").then(|| text.replace("Ada", "Eve")) })
    }
}

#[tokio::test]
async fn the_client_is_given_other_names_in_any_dispatch_of_the_stream() {
    // Neither is a message event, which alone plugins are shown.
    let sent = [
        r#"{"op":0,"t":"READY","s":1,"d":{"users":["Ada"]}}"#,
        r#"{"op":0,"t":"GUILD_CREATE","s":2,"d":{"name":"Ada"}}"#,
    ];
    tokio::time::timeout(TEST_TIMEOUT, async {
        let (acceptor, root) = upstream_tls("gateway.discord.gg");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.expect("accept");
            let tls = acceptor.accept(tcp).await.expect("TLS");
            let mut ws = tokio_tungstenite::accept_async(tls).await.expect("WS");
            let mut packer = Packer::new("zstd-stream");
            for frame in sent {
                let _ = ws.send(Message::Binary(packer.pack(frame))).await;
            }
            while ws.next().await.is_some() {}
        });

        let query = "encoding=json&v=9&compress=zstd-stream";
        let (_proxy, mut ws) = open_gateway(Arc::new(Renames), addr, root, query).await;
        let mut unpacker = Unpacker::new("zstd-stream");
        for frame in sent {
            let Some(Ok(Message::Binary(given))) = ws.next().await else {
                panic!("no frame");
            };
            assert_eq!(unpacker.unpack(&given), frame.replace("Ada", "Eve"));
        }
    })
    .await
    .expect("test timed out");
}

#[test]
fn seeing_names_counts_as_knowing_something_private() {
    assert!(knows_private(&[Permission::ViewUsers]));
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_names_need_their_permission() {
    let loaded = plugin("names", r#""directory""#, MARKS);
    let running = PluginProxyInterceptor::from_plugins(vec![(loaded, Default::default())])
        .await
        .unwrap();
    assert_eq!(given(&running, "READY", ready()).await, ready());
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_renames_accounts_and_members_at_sign_in() {
    let running = running_with(MARKS).await;
    let shown = given(&running, "READY", ready()).await;

    assert_eq!(shown["user"]["global_name"], "DX Me");
    assert_eq!(shown["user"]["username"], "me");
    assert_eq!(shown["user"]["email"], "me@example.com");
    assert_eq!(shown["users"][0]["global_name"], "DX Ada");
    assert_eq!(shown["users"][1]["global_name"], json!(null));
    let members = &shown["merged_members"][0];
    assert_eq!(members[0]["nick"], "DXN Countess");
    // Told of the account's own name, not of what `userView` made of it.
    assert_eq!(members[1]["nick"], "Me (me)");
    assert_eq!(members[2]["nick"], "Still");
    assert_eq!(members[3]["nick"], json!(null));
    assert_eq!(shown["guilds"], ready()["guilds"]);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_renames_wherever_a_name_comes() {
    let running = running_with(MARKS).await;
    let membership = json!({ "roles": [], "joined_at": "2020-01-01", "nick": "Countess" });
    let mut mentioned = user("4", "bob", json!("Bob"));
    mentioned["member"] = membership.clone();
    let message = json!({
        "id": "7",
        "guild_id": "9",
        "content": "hi",
        "author": user("2", "ada", json!("Ada")),
        "member": membership,
        "mentions": [mentioned],
    });
    let shown = given(&running, "MESSAGE_CREATE", message).await;
    assert_eq!(shown["author"]["global_name"], "DX Ada");
    assert_eq!(shown["member"]["nick"], "DXN Countess");
    assert_eq!(shown["mentions"][0]["global_name"], "DX Bob");
    assert_eq!(shown["mentions"][0]["member"]["nick"], "DXN Countess");
    assert_eq!(shown["content"], "hi");

    let early = json!({
        "id": "10",
        "roles": [],
        "members": [{ "user": user("5", "eve", json!(null)), "roles": [], "joined_at": "x" }],
    });
    let shown = given(&running, "INITIAL_GUILD", early).await;
    assert_eq!(shown["members"][0]["user"]["global_name"], "DX eve");
    assert_eq!(shown["members"][0]["nick"], "eve (eve)");

    // A member of whom the frame holds the id only is known from before.
    let update = json!({ "guild_id": "9", "updated_members": [member("2", json!("Lady"))] });
    let shown = given(&running, "PASSIVE_UPDATE_V2", update).await;
    assert_eq!(shown["updated_members"][0]["nick"], "DXN Lady");

    // A webhook's name is its message's own.
    let hook = json!({
        "id": "8", "webhook_id": "6", "content": "",
        "author": user("6", "hook", json!(null)),
    });
    assert_eq!(given(&running, "MESSAGE_CREATE", hook.clone()).await, hook);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_renames_in_answers_to_the_client() {
    let running = running_with(MARKS).await;
    let profile = json!({
        "user": user("2", "ada", json!("Ada")),
        "guild_member": {
            "user": user("2", "ada", json!("Ada")),
            "roles": [], "joined_at": "x", "nick": "Countess",
        },
    });
    let uri = "/api/v9/users/2/profile?with_mutual_guilds=true&guild_id=9";
    let shown = answered(&running, uri, profile).await;
    assert_eq!(shown["user"]["global_name"], "DX Ada");
    assert_eq!(shown["guild_member"]["nick"], "DXN Countess");

    let page = json!([{
        "id": "7", "channel_id": "1", "content": "hi",
        "author": user("2", "ada", json!("Ada")),
    }]);
    let shown = answered(&running, "/api/v9/channels/1/messages?limit=50", page).await;
    assert_eq!(shown[0]["author"]["global_name"], "DX Ada");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_names_sent_back_are_saved_as_they_were() {
    let running = running_with(MARKS).await;
    given(&running, "READY", ready()).await;
    let own = "/api/v9/users/@me";
    let mine = "/api/v9/guilds/9/members/@me";
    let theirs = "/api/v9/guilds/9/members/2";

    let sent = saved(&running, own, json!({ "global_name": "DX Me" })).await;
    assert_eq!(sent, json!({ "global_name": "Me" }));
    let sent = saved(&running, mine, json!({ "nick": "Me (me)" })).await;
    assert_eq!(sent, json!({ "nick": null }));
    let sent = saved(&running, theirs, json!({ "nick": "DXN Countess" })).await;
    assert_eq!(sent, json!({ "nick": "Countess" }));

    // What the user typed goes as typed.
    for (uri, body) in [
        (own, json!({ "global_name": "New" })),
        (mine, json!({ "nick": "New" })),
        (theirs, json!({ "mute": true })),
    ] {
        assert_eq!(saved(&running, uri, body.clone()).await, body);
    }

    // Also once the plugin is gone: Discord may still show what it was given.
    running.sync(Vec::new()).await.unwrap();
    let sent = saved(&running, theirs, json!({ "nick": "DXN Countess" })).await;
    assert_eq!(sent, json!({ "nick": "Countess" }));
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_name_handler_that_throws_changes_nothing() {
    let running = running_with(MARKS).await;
    let data =
        json!({ "users": [user("2", "boom", json!("Boom")), user("3", "ada", json!("Ada"))] });
    let shown = given(&running, "GUILD_MEMBERS_CHUNK", data).await;
    assert_eq!(shown["users"][0]["global_name"], "Boom");
    assert_eq!(shown["users"][1]["global_name"], "DX Ada");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_names_are_asked_once_and_are_given_only_what_is_listed() {
    // Says how often it was asked, and of what.
    let code = r#"export default (dx) => {
        let asked = 0;
        dx.on("userView", (user) => {
            asked += 1;
            user.name = `${asked}:${Object.keys(user).sort().join(",")}`;
        });
    };"#;
    let running = running_with(code).await;
    let first = given(&running, "READY", json!({ "user": ready()["user"] })).await;
    assert_eq!(
        first["user"]["global_name"],
        "1:avatar,banner,bot,id,name,username"
    );
    let again = given(&running, "USER_UPDATE", ready()["user"].clone()).await;
    assert_eq!(again["global_name"], "1:avatar,banner,bot,id,name,username");
    // A changed name is asked about anew.
    let renamed = user("1", "me", json!("Other"));
    let shown = given(&running, "USER_UPDATE", renamed).await;
    assert_eq!(shown["global_name"], "2:avatar,banner,bot,id,name,username");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_names_are_changed_by_one_plugin_after_the_other() {
    let add = |mark: &str| {
        format!(
            r#"export default (dx) => {{
                dx.on("userView", (user) => {{ user.name = `${{user.name}}{mark}`; }});
            }};"#
        )
    };
    let (first, second) = (add("1"), add("2"));
    let running =
        PluginProxyInterceptor::from_plugins(wanted(&[("first", &first), ("second", &second)]))
            .await
            .unwrap();
    let data = user("2", "ada", json!("Ada"));
    let shown = given(&running, "USER_UPDATE", data).await;
    assert_eq!(shown["global_name"], "Ada12");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_names_changing_hands_renews_the_session_once() {
    let running = running_with(MARKS).await;
    assert!(running.reads_server_messages().await);
    assert_eq!(running.full_state().await, FullState::Renew);
    running.asked_full_state();
    assert_eq!(running.full_state().await, FullState::NotWanted);

    // The same plugin as before renews nothing.
    running.sync(wanted(&[("names", MARKS)])).await.unwrap();
    assert_eq!(running.full_state().await, FullState::NotWanted);

    running.sync(Vec::new()).await.unwrap();
    assert_eq!(running.full_state().await, FullState::Renew);
    // The stream is read until the client has been answered on it.
    assert!(running.reads_server_messages().await);
    running.asked_full_state();
    assert!(!running.reads_server_messages().await);
    let data = user("2", "ada", json!("Ada"));
    assert_eq!(given(&running, "USER_UPDATE", data.clone()).await, data);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_names_renewal_does_not_stand_for_the_sign_in_a_directory_plugin_needs() {
    let running = running_with(MARKS).await;
    running.asked_full_state();

    let mut plugins = wanted(&[("names", MARKS)]);
    let asks = plugin("asks", r#""directory""#, "export default () => {};");
    plugins.push((asks, Default::default()));
    running.sync(plugins).await.unwrap();
    assert_eq!(running.full_state().await, FullState::Unasked);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_names_given_as_they_are_are_saved_as_typed() {
    let running = running_with(MARKS).await;
    given(&running, "READY", ready()).await;
    running.sync(Vec::new()).await.unwrap();

    // Discord is given the members again, and then the user clears a nickname.
    assert_eq!(given(&running, "READY", ready()).await, ready());
    for uri in ["/api/v9/guilds/9/members/4", "/api/v9/guilds/9/members/@me"] {
        let reset = json!({ "nick": "" });
        assert_eq!(saved(&running, uri, reset.clone()).await, reset);
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_names_leave_a_part_of_a_user_alone() {
    let running = running_with(MARKS).await;
    let whole = user("1", "me", json!("Me"));
    given(&running, "READY", json!({ "user": whole })).await;
    let part = json!({ "user": { "id": "1", "username": "me" }, "status": "idle" });
    let shown = given(&running, "PRESENCE_UPDATE", part.clone()).await;
    assert_eq!(shown, part);
    let own = "/api/v9/users/@me";
    let sent = saved(&running, own, json!({ "global_name": "DX Me" })).await;
    assert_eq!(sent, json!({ "global_name": "Me" }));
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_name_is_shown_trimmed_and_only_a_text_sets_one() {
    let code = r#"export default (dx) => {
        dx.on("userView", (user) => {
            user.name = user.id === "2" ? `  ${user.name} !  ` : undefined;
        });
        dx.on("memberView", (member) => { member.nick = undefined; });
    };"#;
    let running = running_with(code).await;
    let data = json!({
        "guild_id": "9",
        "users": [user("2", "ada", json!("Ada")), user("3", "eve", json!("Eve"))],
        "updated_members": [member("3", json!("Lady"))],
    });
    let shown = given(&running, "PASSIVE_UPDATE_V2", data).await;
    assert_eq!(shown["users"][0]["global_name"], "Ada !");
    assert_eq!(shown["users"][1]["global_name"], "Eve");
    assert_eq!(shown["updated_members"][0]["nick"], "Lady");
}

#[test]
fn a_name_plugin_that_stores_could_tell_of_people_when_it_fails() {
    let stores = plugin("names", r#""view.users", "storage""#, "");
    assert!(stores.manifest.may_tell_private());
    let shows = plugin("names", r#""view.users""#, "");
    assert!(!shows.manifest.may_tell_private());
}
