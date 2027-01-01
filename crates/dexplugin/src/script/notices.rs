//! What handlers are given of the server's notices about reactions, activity,
//! people and places, from the frame's `d`. Only the fields written here are
//! taken; nothing in them can be answered.

use serde_json::{json, Map, Value};

/// What is told of one thing: its id, and the fields.
type Told = Vec<(String, Value)>;

/// `fields` of `data` under their names for a script, leaving out what is not
/// there.
fn pick(data: &Value, fields: &[(&str, &str)]) -> Map<String, Value> {
    (fields.iter())
        .filter(|(from, _)| !data[*from].is_null())
        .map(|(from, to)| (to.to_string(), data[*from].clone()))
        .collect()
}

/// `fields`, told of the thing `id` names; nothing without it.
fn told(id: &Value, fields: Map<String, Value>) -> Told {
    let id = id.as_str().map(str::to_string);
    id.map(|id| (id, Value::Object(fields)))
        .into_iter()
        .collect()
}

const REACTED: [(&str, &str); 4] = [
    ("message_id", "messageId"),
    ("channel_id", "channelId"),
    ("guild_id", "guildId"),
    ("user_id", "userId"),
];

/// A custom emoji has an id; a Unicode one is its own name.
fn reaction(data: &Value) -> Map<String, Value> {
    let mut fields = pick(data, &REACTED);
    if data["emoji"].is_object() {
        let emoji = pick(&data["emoji"], &[("id", "id"), ("name", "name")]);
        fields.insert("emoji".into(), emoji.into());
    }
    fields
}

/// Also the many at once that a user's client is sent.
pub(crate) fn reaction_added(data: &Value) -> Told {
    let Some(many) = data["reactions"].as_array() else {
        return told(&data["message_id"], reaction(data));
    };
    let mut all = Vec::new();
    for one in many {
        for user in one["users"].as_array().into_iter().flatten() {
            let mut fields = reaction(data);
            fields.extend(reaction(one));
            fields.insert("userId".into(), user.clone());
            all.extend(told(&data["message_id"], fields));
        }
    }
    all
}

/// One user's, every user's of an emoji, or all of a message's.
pub(crate) fn reaction_removed(data: &Value) -> Told {
    told(&data["message_id"], reaction(data))
}

pub(crate) fn typing(data: &Value) -> Told {
    let fields = [
        ("channel_id", "channelId"),
        ("guild_id", "guildId"),
        ("user_id", "userId"),
    ];
    told(&data["user_id"], pick(data, &fields))
}

pub(crate) fn presence(data: &Value) -> Told {
    let user = &data["user"]["id"];
    let mut fields = pick(data, &[("guild_id", "guildId"), ("status", "status")]);
    fields.insert("userId".into(), user.clone());
    let platforms = [("desktop", "desktop"), ("mobile", "mobile"), ("web", "web")];
    let platforms = pick(&data["client_status"], &platforms);
    fields.insert("platforms".into(), platforms.into());
    let activities: Vec<Value> = (data["activities"].as_array().into_iter().flatten())
        .map(|activity| {
            let kept = [
                ("type", "type"),
                ("name", "name"),
                ("details", "details"),
                ("state", "state"),
                ("application_id", "applicationId"),
            ];
            pick(activity, &kept).into()
        })
        .collect();
    fields.insert("activities".into(), activities.into());
    told(user, fields)
}

/// Also the many at once Discord tells of servers that are not open.
pub(crate) fn voice(data: &Value) -> Told {
    let guild = &data["guild_id"];
    if data["user_id"].is_string() {
        return voice_state(data, guild);
    }
    let list = |name: &str| data[name].as_array().into_iter().flatten();
    let updated = list("updated_voice_states").flat_map(|state| voice_state(state, guild));
    // Those who left are given by id alone.
    let left = list("removed_voice_states")
        .flat_map(|user| voice_state(&json!({ "user_id": user }), guild));
    updated.chain(left).collect()
}

fn voice_state(data: &Value, guild: &Value) -> Told {
    let fields = [
        ("user_id", "userId"),
        ("channel_id", "channelId"),
        ("guild_id", "guildId"),
        ("mute", "mute"),
        ("deaf", "deaf"),
        ("self_mute", "selfMute"),
        ("self_deaf", "selfDeaf"),
        ("self_video", "video"),
        ("self_stream", "streaming"),
    ];
    let mut fields = pick(data, &fields);
    if !guild.is_null() {
        fields.entry("guildId").or_insert_with(|| guild.clone());
    }
    // A call's has none of these; a script may count on them.
    for name in ["mute", "deaf", "selfMute", "selfDeaf", "video", "streaming"] {
        fields.entry(name).or_insert(json!(false));
    }
    told(&data["user_id"], fields)
}

pub(crate) fn relationship(data: &Value) -> Told {
    let mut fields = Map::new();
    fields.insert("userId".into(), data["id"].clone());
    if let Some(name) = data["type"].as_u64().and_then(relationship_name) {
        fields.insert("relationship".into(), name.into());
    }
    told(&data["id"], fields)
}

/// Discord's number for a relationship, as `dexcord.d.ts` names it.
pub(crate) fn relationship_name(kind: u64) -> Option<&'static str> {
    match kind {
        1 => Some("friend"),
        2 => Some("blocked"),
        3 => Some("incomingRequest"),
        4 => Some("outgoingRequest"),
        _ => None,
    }
}

/// A server that comes or changes. One Discord cannot reach is told of neither
/// way.
pub(crate) fn server(data: &Value) -> Told {
    if data["unavailable"] == true {
        return Vec::new();
    }
    let mut fields = pick(data, &[("id", "id")]);
    let name = [&data["properties"]["name"], &data["name"]];
    if let Some(name) = name.into_iter().find(|name| name.is_string()) {
        fields.insert("name".into(), name.clone());
    }
    told(&data["id"], fields)
}

pub(crate) fn channel(data: &Value) -> Told {
    let fields = [
        ("id", "id"),
        ("type", "type"),
        ("guild_id", "guildId"),
        ("name", "name"),
        ("parent_id", "parentId"),
    ];
    told(&data["id"], pick(data, &fields))
}

pub(crate) fn member(data: &Value) -> Told {
    let user = &data["user"]["id"];
    let mut fields = pick(data, &[("guild_id", "guildId"), ("roles", "roles")]);
    // A nickname that was cleared is `null`, and told as such.
    if let Some(nick) = data.get("nick") {
        fields.insert("nick".into(), nick.clone());
    }
    fields.insert("userId".into(), user.clone());
    told(user, fields)
}
