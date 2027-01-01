//! What a script is told of reactions, activity, people and places. The tests
//! need the built engine (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::directory::ready;
use crate::script_plugins::manifest;
use dexplugin::runtime::{told_first, PluginInstance, PluginRuntime, RuntimeOptions};
use dexproxy::{
    GatewayDirection, GatewayMessage, InterceptAction, PluginProxyInterceptor, ProxyInterceptor,
};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

const ALL: &str = r#""messages", "activity.read", "directory""#;

/// Logs every notice as one line of JSON.
const LOGS: &str = r#"export default (dx) => {
    for (const name of [
        "messageReactionAdd", "messageReactionRemove", "typingStart", "presenceUpdate",
        "voiceStateUpdate", "relationshipAdd", "relationshipRemove", "guildCreate",
        "guildUpdate", "guildDelete", "channelCreate", "channelUpdate", "channelDelete",
        "guildMemberAdd", "guildMemberUpdate", "guildMemberRemove",
    ]) {
        dx.on(name, (event) => dx.log.info(JSON.stringify([name, event])));
    }
};"#;

async fn instance(
    permissions: &str,
    source: &str,
    options: RuntimeOptions,
) -> dexcore::DexResult<PluginInstance> {
    let plugin = dexplugin::LoadedPlugin {
        manifest: manifest(permissions, "").unwrap(),
        path: std::env::temp_dir(),
        code: source.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    PluginRuntime::with_options(options)
        .unwrap()
        .instantiate(&plugin)
        .await
}

/// What the script is told of one frame.
async fn told(plugin: &mut PluginInstance, kind: &str, data: Value) -> Vec<Value> {
    let before = plugin.kept_log().len();
    let frame = json!({ "op": 0, "t": kind, "s": 1, "d": data }).to_string();
    let kept = plugin.kept_of("s2c", &frame).await.expect("handled");
    assert!(kept.is_empty(), "{kind}");
    (plugin.kept_log()[before..].iter())
        .map(|line| {
            let text = &line[line.find('[').expect("a logged event")..];
            serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {line}"))
        })
        .collect()
}

async fn logging() -> PluginInstance {
    let options = RuntimeOptions {
        for_author: true,
        ..RuntimeOptions::default()
    };
    instance(ALL, LOGS, options).await.expect("starts")
}

#[tokio::test]
#[ignore = "needs the built engine, see dev/build-js.ps1"]
async fn script_is_told_of_each_notice_with_its_listed_fields() {
    let mut plugin = logging().await;
    let reaction = json!({
        "message_id": "1", "channel_id": "2", "guild_id": "3", "user_id": "4",
        "emoji": { "id": null, "name": "+1", "animated": false },
        "member": { "user": { "id": "4" } },
    });
    let reacted = json!({
        "messageId": "1", "channelId": "2", "guildId": "3", "userId": "4",
        "emoji": { "name": "+1" },
    });
    let voice = json!({
        "user_id": "4", "channel_id": "2", "guild_id": "3", "self_mute": true,
        "session_id": "secret-session",
    });
    let cases = [
        (
            "MESSAGE_REACTION_ADD",
            reaction.clone(),
            "messageReactionAdd",
            reacted.clone(),
        ),
        (
            "MESSAGE_REACTION_REMOVE",
            reaction,
            "messageReactionRemove",
            reacted,
        ),
        (
            "MESSAGE_REACTION_REMOVE_ALL",
            json!({ "message_id": "1", "channel_id": "2" }),
            "messageReactionRemove",
            json!({ "messageId": "1", "channelId": "2" }),
        ),
        (
            "TYPING_START",
            json!({ "channel_id": "2", "user_id": "4", "timestamp": 5 }),
            "typingStart",
            json!({ "channelId": "2", "userId": "4" }),
        ),
        (
            "PRESENCE_UPDATE",
            json!({
                "user": { "id": "4" }, "status": "idle", "client_status": { "web": "idle" },
                "activities": [{ "type": 0, "name": "Game", "session_id": "secret-session" }],
            }),
            "presenceUpdate",
            json!({
                "userId": "4", "status": "idle", "platforms": { "web": "idle" },
                "activities": [{ "type": 0, "name": "Game" }],
            }),
        ),
        (
            "VOICE_STATE_UPDATE",
            voice,
            "voiceStateUpdate",
            json!({
                "userId": "4", "channelId": "2", "guildId": "3", "mute": false, "deaf": false,
                "selfMute": true, "selfDeaf": false, "video": false, "streaming": false,
            }),
        ),
        (
            "RELATIONSHIP_ADD",
            json!({ "id": "4", "type": 1, "user": { "id": "4", "username": "a" } }),
            "relationshipAdd",
            json!({ "userId": "4", "relationship": "friend" }),
        ),
        (
            "RELATIONSHIP_REMOVE",
            json!({ "id": "4", "type": 2 }),
            "relationshipRemove",
            json!({ "userId": "4", "relationship": "blocked" }),
        ),
        (
            "GUILD_CREATE",
            json!({ "id": "3", "properties": { "name": "Server" }, "channels": [] }),
            "guildCreate",
            json!({ "id": "3", "name": "Server" }),
        ),
        (
            "GUILD_UPDATE",
            json!({ "id": "3", "name": "Renamed" }),
            "guildUpdate",
            json!({ "id": "3", "name": "Renamed" }),
        ),
        (
            "GUILD_DELETE",
            json!({ "id": "3" }),
            "guildDelete",
            json!({ "id": "3" }),
        ),
        (
            "CHANNEL_CREATE",
            json!({ "id": "2", "type": 0, "guild_id": "3", "name": "a", "topic": "t" }),
            "channelCreate",
            json!({ "id": "2", "type": 0, "guildId": "3", "name": "a" }),
        ),
        (
            "THREAD_UPDATE",
            json!({ "id": "5", "type": 11, "parent_id": "2" }),
            "channelUpdate",
            json!({ "id": "5", "type": 11, "parentId": "2" }),
        ),
        (
            "CHANNEL_DELETE",
            json!({ "id": "2", "type": 0 }),
            "channelDelete",
            json!({ "id": "2", "type": 0 }),
        ),
        (
            "GUILD_MEMBER_ADD",
            json!({ "guild_id": "3", "user": { "id": "4" }, "roles": [], "joined_at": "x" }),
            "guildMemberAdd",
            json!({ "guildId": "3", "userId": "4", "roles": [] }),
        ),
        (
            "GUILD_MEMBER_UPDATE",
            json!({ "guild_id": "3", "user": { "id": "4" }, "nick": "N", "roles": ["9"] }),
            "guildMemberUpdate",
            json!({ "guildId": "3", "userId": "4", "nick": "N", "roles": ["9"] }),
        ),
        (
            "GUILD_MEMBER_REMOVE",
            json!({ "guild_id": "3", "user": { "id": "4" } }),
            "guildMemberRemove",
            json!({ "guildId": "3", "userId": "4" }),
        ),
    ];
    for (kind, data, name, event) in cases {
        let heard = told(&mut plugin, kind, data).await;
        assert_eq!(heard, [json!([name, event])], "{kind}");
    }

    // An author's log keeps 20 lines only.
    let mut plugin = logging().await;
    let many = json!({ "message_id": "1", "channel_id": "2", "reactions": [
        { "emoji": { "id": "7", "name": "x" }, "users": ["4", "5"] },
    ]});
    let heard = told(&mut plugin, "MESSAGE_REACTION_ADD_MANY", many).await;
    let users: Vec<_> = heard.iter().map(|line| &line[1]["userId"]).collect();
    assert_eq!(users, ["4", "5"]);
    assert_eq!(heard[0][1]["emoji"], json!({ "id": "7", "name": "x" }));

    let passive = json!({
        "guild_id": "3",
        "updated_voice_states": [{ "user_id": "4", "channel_id": "2" }],
        "removed_voice_states": ["5"],
    });
    let heard = told(&mut plugin, "PASSIVE_UPDATE_V2", passive).await;
    let places: Vec<_> = (heard.iter())
        .map(|line| {
            (
                &line[1]["userId"],
                &line[1]["guildId"],
                &line[1]["channelId"],
            )
        })
        .collect();
    let (joined, left) = (json!("4"), json!("5"));
    let (guild, channel) = (json!("3"), json!("2"));
    assert_eq!(
        places,
        [(&joined, &guild, &channel), (&left, &guild, &Value::Null)]
    );

    let cleared = json!({ "guild_id": "3", "user": { "id": "4" }, "nick": null });
    let heard = told(&mut plugin, "GUILD_MEMBER_UPDATE", cleared).await;
    assert_eq!(heard[0][1].get("nick"), Some(&Value::Null));

    // A server out of reach for a while has not gone, nor come.
    let away = json!({ "id": "3", "unavailable": true });
    for kind in ["GUILD_DELETE", "GUILD_CREATE"] {
        assert!(told(&mut plugin, kind, away.clone()).await.is_empty());
    }
}

#[tokio::test]
#[ignore = "needs the built engine, see dev/build-js.ps1"]
async fn script_hears_a_notice_only_with_its_permission() {
    for (event, permission) in [
        ("messageReactionAdd", r#""messages.read""#),
        ("typingStart", r#""activity.read""#),
        ("presenceUpdate", r#""activity.read""#),
        ("guildDelete", r#""directory""#),
    ] {
        let source = format!(r#"export default (dx) => dx.on("{event}", () => {{}});"#);
        let options = RuntimeOptions::default;
        assert!(
            instance(permission, &source, options()).await.is_ok(),
            "{event}"
        );
        // Every other permission here is not enough.
        let others: Vec<&str> = [r#""messages.read""#, r#""activity.read""#, r#""directory""#]
            .into_iter()
            .filter(|other| *other != permission)
            .collect();
        let refused = instance(&others.join(", "), &source, options()).await;
        assert!(refused.is_err(), "{event}");
    }
}

#[test]
fn a_removal_is_told_before_the_directory_takes_it_in() {
    let frame = |kind: &str| json!({ "op": 0, "t": kind, "d": {} }).to_string();
    let before = [
        "GUILD_DELETE",
        "GUILD_MEMBER_REMOVE",
        "VOICE_STATE_UPDATE",
        "PASSIVE_UPDATE_V2",
    ];
    for kind in before {
        assert!(told_first(&frame(kind)), "{kind}");
    }
    for kind in ["GUILD_CREATE", "CHANNEL_UPDATE", "MESSAGE_CREATE"] {
        assert!(!told_first(&frame(kind)), "{kind}");
    }
}

/// Keeps the deletion of message `1` if the server's name was still known as it
/// went, and that of `2` if a new channel was known as it was made.
const LOOKS: &str = r#"export default (dx) => {
    const right = {};
    dx.on("guildDelete", ({ id }) => { right["1"] = dx.guilds.get(id)?.name === "Server"; });
    dx.on("channelCreate", ({ id }) => { right["2"] = dx.channels.get(id)?.name === "new"; });
    dx.on("messageDelete", (event) => { if (right[event.id]) event.keep(); });
};"#;

#[tokio::test]
#[ignore = "needs the built engine, see dev/build-js.ps1"]
async fn script_looks_up_what_goes_and_what_is_new() {
    let mut interceptor = PluginProxyInterceptor::new();
    let options = RuntimeOptions {
        directory: interceptor.directory(),
        ..RuntimeOptions::default()
    };
    let permissions = r#""directory", "messages""#;
    let plugin = instance(permissions, LOOKS, options).await.expect("starts");
    interceptor.add_plugin(plugin);
    let observe = |frame: Value| {
        let interceptor = &interceptor;
        async move {
            interceptor.observe_server_message(&frame.to_string()).await;
        }
    };
    observe(ready()).await;
    observe(json!({ "t": "CHANNEL_CREATE", "d": {
        "id": "40", "type": 0, "guild_id": "10", "name": "new",
    }}))
    .await;
    observe(json!({ "t": "GUILD_DELETE", "d": { "id": "10" } })).await;
    for id in ["1", "2"] {
        let deleted = json!({ "op": 0, "t": "MESSAGE_DELETE", "d": {
            "id": id, "channel_id": "40",
        }});
        let action = interceptor
            .on_gateway_message(GatewayMessage {
                direction: GatewayDirection::ServerToClient,
                frame: Message::Text(deleted.to_string()),
            })
            .await;
        assert!(
            matches!(action, InterceptAction::Suppress),
            "{id}: {action:?}"
        );
    }
}
