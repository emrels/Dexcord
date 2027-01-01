//! What the host keeps of the server's messages for plugins that may ask.

use dexplugin::directory::{DirectoryCounts, Lookup, SharedDirectory};
use serde_json::{json, Value};

/// Fields no plugin is to get, each with a value that can be searched for.
const SECRETS: [&str; 9] = [
    "secret-token",
    "secret@example.org",
    "+15550100",
    "secret-session",
    "secret-access",
    "secret-analytics",
    "secret-hash",
    "secret-bio",
    "secret-content",
];

/// A sign-in as the server sends it when the client claims no cached server.
pub(crate) fn ready() -> Value {
    json!({ "t": "READY", "s": 1, "op": 0, "d": {
        "session_id": "secret-session",
        "analytics_token": "secret-analytics",
        "auth_session_id_hash": "secret-hash",
        "connected_accounts": [{ "id": "1", "access_token": "secret-access" }],
        "user": {
            "id": "100", "username": "me", "global_name": "Me",
            "email": "secret@example.org", "phone": "+15550100", "bio": "secret-bio",
            "token": "secret-token",
        },
        "users": [
            { "id": "200", "username": "friend", "global_name": null, "avatar": "abc" },
            { "id": "300", "username": "helper", "bot": true },
        ],
        "guilds": [{
            "id": "10",
            "properties": { "name": "Server", "owner_id": "200", "icon": "def" },
            "member_count": 2,
            "roles": [
                { "id": "10", "name": "@everyone", "position": 0, "permissions": "1024" },
                { "id": "11", "name": "Admin", "position": 1, "color": 255, "permissions": "8" },
            ],
            "channels": [
                { "id": "20", "type": 0, "name": "general", "topic": "talk", "position": 1 },
                { "id": "21", "type": 2, "name": "Voice" },
            ],
        }],
        "merged_members": [[{ "user_id": "100", "roles": ["11"], "nick": "Boss" }]],
        "private_channels": [{ "id": "30", "type": 1, "recipient_ids": ["200"] }],
        "relationships": [{ "id": "200", "type": 1, "user_id": "200" }],
    }})
}

fn filled() -> SharedDirectory {
    let directory = SharedDirectory::default();
    assert!(directory.apply(&ready().to_string()));
    directory
}

fn apply(directory: &SharedDirectory, kind: &str, data: Value) {
    let frame = json!({ "t": kind, "s": 2, "op": 0, "d": data });
    assert!(!directory.apply(&frame.to_string()));
}

fn look(directory: &SharedDirectory, lookup: Lookup) -> Value {
    directory.look(&lookup).unwrap_or(Value::Null)
}

fn user(directory: &SharedDirectory, id: &str) -> Value {
    look(directory, Lookup::User { id: id.into() })
}

fn guild(directory: &SharedDirectory) -> Value {
    look(directory, Lookup::Guild { id: "10".into() })
}

fn channel(directory: &SharedDirectory, id: &str) -> Value {
    look(directory, Lookup::Channel { id: id.into() })
}

fn member(directory: &SharedDirectory, user: &str) -> Value {
    let (guild, user) = ("10".into(), user.into());
    look(directory, Lookup::Member { guild, user })
}

fn voice(directory: &SharedDirectory, user: &str) -> Value {
    look(directory, Lookup::Voice { user: user.into() })
}

#[test]
fn a_sign_in_tells_of_people_and_places() {
    let directory = filled();
    assert!(directory.is_filled());
    assert_eq!(
        look(&directory, Lookup::Me {}),
        json!({ "id": "100", "name": "Me", "username": "me", "bot": false })
    );
    assert_eq!(
        user(&directory, "200"),
        json!({
            "id": "200", "name": "friend", "username": "friend", "bot": false,
            "avatar": "abc", "relationship": "friend",
        })
    );
    let server = guild(&directory);
    assert_eq!(server["name"], "Server");
    assert_eq!(server["ownerId"], "200");
    assert_eq!(server["memberCount"], 2);
    assert_eq!(server["channelIds"], json!(["20", "21"]));
    assert_eq!(server["roles"][0]["name"], "Admin");
    assert_eq!(server["roles"][0]["permissions"], "8");
    assert_eq!(
        channel(&directory, "20"),
        json!({
            "id": "20", "type": 0, "guildId": "10", "name": "general",
            "topic": "talk", "position": 1,
        })
    );
    assert_eq!(channel(&directory, "30")["recipientIds"], json!(["200"]));
    assert_eq!(
        member(&directory, "100"),
        json!({ "guildId": "10", "userId": "100", "nick": "Boss", "roles": ["11"] })
    );
    assert_eq!(user(&directory, "999"), Value::Null);
}

#[test]
fn nothing_but_the_listed_fields_is_kept() {
    let directory = filled();
    apply(
        &directory,
        "MESSAGE_CREATE",
        json!({
            "guild_id": "10", "content": "secret-content",
            "author": { "id": "400", "username": "writer", "email": "secret@example.org" },
            "member": { "roles": [], "session_id": "secret-session" },
        }),
    );
    apply(
        &directory,
        "USER_UPDATE",
        json!({ "id": "100", "username": "me", "token": "secret-token" }),
    );
    apply(
        &directory,
        "VOICE_STATE_UPDATE",
        json!({
            "guild_id": "10", "channel_id": "21", "user_id": "400",
            "session_id": "secret-session",
        }),
    );
    assert_eq!(user(&directory, "400")["name"], "writer");
    // Everything that is held, not only what a lookup gives.
    let held = format!("{directory:?}");
    for secret in SECRETS {
        assert!(!held.contains(secret), "{secret}");
    }
}

/// The server on screen, as it comes ahead of a sign-in.
pub(crate) fn initial_guild() -> Value {
    json!({ "t": "INITIAL_GUILD", "s": 1, "op": 0, "d": {
        "id": "50",
        "properties": { "name": "Open" },
        "channels": [{ "id": "60", "name": "here", "type": 0 }],
    }})
}

fn open_name(directory: &SharedDirectory) -> Value {
    look(directory, Lookup::Guild { id: "50".into() })["name"].clone()
}

#[test]
fn the_server_sent_ahead_of_the_sign_in_is_kept() {
    // Also over a session that ran before, of which nothing is left.
    let directory = filled();
    directory.signing_in();
    assert!(!directory.apply(&initial_guild().to_string()));
    let sign_in = json!({ "t": "READY", "d": { "user": { "id": "100" }, "guilds": [] } });
    assert!(directory.apply(&sign_in.to_string()));
    assert_eq!(open_name(&directory), "Open");
    assert_eq!(channel(&directory, "60")["guildId"], "50");
    assert_eq!(guild(&directory), Value::Null);

    // A later session says again what it has.
    assert!(directory.apply(&sign_in.to_string()));
    assert_eq!(open_name(&directory), Value::Null);
    assert_eq!(channel(&directory, "60"), Value::Null);
}

#[test]
fn what_came_ahead_of_a_sign_in_that_never_followed_is_dropped() {
    let directory = SharedDirectory::default();
    assert!(!directory.apply(&initial_guild().to_string()));
    directory.signing_in();
    assert!(directory.apply(&ready().to_string()));
    assert_eq!(open_name(&directory), Value::Null);

    // Nor does it last through a time in which no plugin may ask.
    assert!(!directory.apply(&initial_guild().to_string()));
    directory.clear();
    assert!(directory.apply(&ready().to_string()));
    assert_eq!(open_name(&directory), Value::Null);
}

#[test]
fn servers_channels_and_roles_follow_the_updates() {
    let directory = filled();
    apply(
        &directory,
        "CHANNEL_UPDATE",
        json!({ "id": "20", "type": 0, "guild_id": "10", "name": "lobby" }),
    );
    assert_eq!(channel(&directory, "20")["name"], "lobby");
    assert_eq!(channel(&directory, "20").get("topic"), None);
    apply(&directory, "CHANNEL_DELETE", json!({ "id": "21" }));
    apply(
        &directory,
        "THREAD_CREATE",
        json!({ "id": "22", "type": 11, "guild_id": "10", "name": "side", "parent_id": "20" }),
    );
    assert_eq!(guild(&directory)["channelIds"], json!(["20", "22"]));

    apply(
        &directory,
        "GUILD_ROLE_UPDATE",
        json!({ "guild_id": "10", "role": { "id": "11", "name": "Mod", "position": 1 } }),
    );
    apply(
        &directory,
        "GUILD_ROLE_DELETE",
        json!({ "guild_id": "10", "role_id": "10" }),
    );
    let roles = guild(&directory)["roles"].clone();
    assert_eq!(roles.as_array().unwrap().len(), 1);
    assert_eq!(roles[0]["name"], "Mod");

    // An update names only what it is about.
    apply(
        &directory,
        "GUILD_UPDATE",
        json!({ "id": "10", "name": "Renamed", "owner_id": "100" }),
    );
    assert_eq!(guild(&directory)["name"], "Renamed");
    assert_eq!(guild(&directory)["memberCount"], 2);
    assert_eq!(guild(&directory)["channelIds"], json!(["20", "22"]));

    // An outage is no leaving.
    apply(
        &directory,
        "GUILD_DELETE",
        json!({ "id": "10", "unavailable": true }),
    );
    assert_eq!(guild(&directory)["name"], "Renamed");
    apply(&directory, "GUILD_DELETE", json!({ "id": "10" }));
    assert_eq!(guild(&directory), Value::Null);
    assert_eq!(channel(&directory, "20"), Value::Null);
    assert_eq!(member(&directory, "100"), Value::Null);
    assert_eq!(channel(&directory, "30")["type"], 1);
}

#[test]
fn members_and_relationships_follow_the_updates() {
    let directory = filled();
    apply(
        &directory,
        "GUILD_MEMBER_ADD",
        json!({ "guild_id": "10", "user": { "id": "400", "username": "new" }, "roles": [] }),
    );
    assert_eq!(member(&directory, "400")["roles"], json!([]));
    assert_eq!(guild(&directory)["memberCount"], 3);
    apply(
        &directory,
        "GUILD_MEMBER_REMOVE",
        json!({ "guild_id": "10", "user": { "id": "400" } }),
    );
    assert_eq!(member(&directory, "400"), Value::Null);
    assert_eq!(guild(&directory)["memberCount"], 2);

    apply(
        &directory,
        "GUILD_MEMBER_LIST_UPDATE",
        json!({
            "guild_id": "10", "member_count": 9,
            "ops": [
                { "op": "SYNC", "items": [
                    { "group": { "id": "online" } },
                    { "member": { "user": { "id": "500", "username": "listed" }, "roles": ["11"] } },
                ]},
                { "op": "UPDATE", "item": { "member": {
                    "user": { "id": "600", "username": "moved" }, "nick": "M", "roles": [],
                }}},
            ],
        }),
    );
    assert_eq!(guild(&directory)["memberCount"], 9);
    assert_eq!(member(&directory, "500")["roles"], json!(["11"]));
    assert_eq!(member(&directory, "600")["nick"], "M");

    apply(
        &directory,
        "RELATIONSHIP_REMOVE",
        json!({ "id": "200", "type": 1 }),
    );
    assert_eq!(user(&directory, "200").get("relationship"), None);
    apply(
        &directory,
        "RELATIONSHIP_ADD",
        json!({ "id": "700", "type": 2, "user": { "id": "700", "username": "blocked" } }),
    );
    assert_eq!(user(&directory, "700")["relationship"], "blocked");
}

#[test]
fn voice_follows_the_user_between_channels() {
    let directory = filled();
    apply(
        &directory,
        "READY_SUPPLEMENTAL",
        json!({
            "guilds": [{ "id": "10", "voice_states": [
                { "user_id": "200", "channel_id": "21", "self_mute": true },
            ]}],
            "merged_members": [[{ "user_id": "200", "roles": [] }]],
        }),
    );
    assert_eq!(
        voice(&directory, "200"),
        json!({
            "userId": "200", "channelId": "21", "guildId": "10", "mute": false,
            "deaf": false, "selfMute": true, "selfDeaf": false, "video": false,
            "streaming": false,
        })
    );
    assert_eq!(member(&directory, "200")["roles"], json!([]));
    // Leaving another server's voice says nothing of this one.
    apply(
        &directory,
        "VOICE_STATE_UPDATE",
        json!({ "guild_id": "99", "channel_id": null, "user_id": "200" }),
    );
    assert_eq!(voice(&directory, "200")["channelId"], "21");
    apply(
        &directory,
        "VOICE_STATE_UPDATE",
        json!({ "guild_id": "10", "channel_id": null, "user_id": "200" }),
    );
    assert_eq!(voice(&directory, "200"), Value::Null);
}

#[test]
fn a_new_sign_in_starts_over() {
    let directory = filled();
    let counts = directory.counts();
    let expected = DirectoryCounts {
        users: 3,
        guilds: 1,
        channels: 3,
        members: 1,
    };
    assert_eq!(counts, expected);
    let empty = json!({ "t": "READY", "d": { "user": { "id": "1", "username": "other" } } });
    assert!(directory.apply(&empty.to_string()));
    assert_eq!(guild(&directory), Value::Null);
    assert_eq!(directory.counts().users, 1);
    directory.clear();
    assert!(!directory.is_filled());
    assert_eq!(directory.counts(), DirectoryCounts::default());
}

#[test]
fn an_entry_that_cannot_be_read_costs_only_itself() {
    let directory = SharedDirectory::default();
    let mut frame = ready();
    frame["d"]["users"][0] = json!({ "id": 5 });
    frame["d"]["guilds"][0]["channels"][0] = json!("no channel");
    assert!(directory.apply(&frame.to_string()));
    assert_eq!(user(&directory, "300")["bot"], true);
    assert_eq!(channel(&directory, "21")["name"], "Voice");
    assert!(!directory.apply("not a frame"));
}

#[test]
fn calls_and_servers_sent_anew_leave_nobody_in_voice_who_left() {
    let directory = filled();
    apply(
        &directory,
        "CALL_CREATE",
        json!({ "channel_id": "30", "voice_states": [{ "user_id": "200", "channel_id": "30" }] }),
    );
    assert_eq!(voice(&directory, "200")["channelId"], "30");
    apply(&directory, "CALL_DELETE", json!({ "channel_id": "30" }));
    assert_eq!(voice(&directory, "200"), Value::Null);

    let server = json!({ "id": "10", "voice_states": [{ "user_id": "200", "channel_id": "21" }] });
    apply(&directory, "GUILD_CREATE", server);
    assert_eq!(voice(&directory, "200")["channelId"], "21");
    apply(
        &directory,
        "GUILD_CREATE",
        json!({ "id": "10", "voice_states": [] }),
    );
    assert_eq!(voice(&directory, "200"), Value::Null);

    apply(
        &directory,
        "READY_SUPPLEMENTAL",
        json!({ "lazy_private_channels": [{ "id": "31", "type": 1, "recipient_ids": ["300"] }] }),
    );
    assert_eq!(channel(&directory, "31")["recipientIds"], json!(["300"]));
}
