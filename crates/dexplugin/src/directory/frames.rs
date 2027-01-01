//! Which of the server's messages change the directory, and how.

use super::entries::{each, read, role};
use super::wire::WireUser;
use super::{Directory, SharedDirectory};
use serde::Deserialize;
use serde_json::Value;

pub(super) fn apply(shared: &SharedDirectory, payload: &str) -> bool {
    #[derive(Deserialize)]
    struct Kind<'a> {
        #[serde(borrow)]
        t: Option<std::borrow::Cow<'a, str>>,
    }
    let Some(kind) = serde_json::from_str::<Kind>(payload).ok().and_then(|k| k.t) else {
        return false;
    };
    if !matters(&kind) {
        return false;
    }
    let Ok(frame) = serde_json::from_str::<Value>(payload) else {
        return false;
    };
    let mut directory = shared.write();
    directory.take(&kind, &frame["d"]);
    kind == "READY"
}

fn matters(kind: &str) -> bool {
    const PREFIXES: [&str; 8] = [
        "CALL_",
        "GUILD_",
        "CHANNEL_",
        "THREAD_",
        "RELATIONSHIP_",
        "MESSAGE_CREATE",
        "MESSAGE_UPDATE",
        "READY",
    ];
    const OTHERS: [&str; 5] = [
        "INITIAL_GUILD",
        "PASSIVE_UPDATE_V2",
        "VOICE_STATE_UPDATE",
        "USER_UPDATE",
        "TYPING_START",
    ];
    PREFIXES.iter().any(|prefix| kind.starts_with(prefix)) || OTHERS.contains(&kind)
}

impl Directory {
    fn take(&mut self, kind: &str, data: &Value) {
        let guild = data["guild_id"].as_str();
        match kind {
            "READY" => self.sign_in(data),
            "READY_SUPPLEMENTAL" => {
                for (index, entry) in each(&data["guilds"]).enumerate() {
                    let Some(id) = entry["id"].as_str() else {
                        continue;
                    };
                    self.members(id, &data["merged_members"][index]);
                    self.voices(Some(id), &entry["voice_states"]);
                }
                for channel in each(&data["lazy_private_channels"]) {
                    self.channel(channel, None);
                }
            }
            // A call in a direct or group conversation.
            "CALL_CREATE" => self.voices(None, &data["voice_states"]),
            "CALL_DELETE" => {
                if let Some(channel) = data["channel_id"].as_str() {
                    (self.voice).retain(|_, voice| voice.channel_id != channel);
                }
            }
            "GUILD_CREATE" | "GUILD_UPDATE" => self.server(data),
            // The server that is on screen comes ahead of the sign-in, which
            // then leaves it out.
            "INITIAL_GUILD" => {
                self.server(data);
                let early = self.early.get_or_insert_with(Default::default);
                early.server(data);
            }
            // One that is only out of reach for a while is not gone.
            "GUILD_DELETE" if data["unavailable"] != true => {
                let Some(id) = data["id"].as_str() else {
                    return;
                };
                self.guilds.remove(id);
                self.members.remove(id);
                (self.channels).retain(|_, channel| channel.guild_id.as_deref() != Some(id));
                (self.voice).retain(|_, voice| voice.guild_id.as_deref() != Some(id));
            }
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "THREAD_CREATE" | "THREAD_UPDATE" => {
                self.channel(data, guild);
            }
            "THREAD_LIST_SYNC" => {
                for thread in each(&data["threads"]) {
                    self.channel(thread, guild);
                }
            }
            "CHANNEL_DELETE" | "THREAD_DELETE" => {
                if let Some(id) = data["id"].as_str() {
                    self.channels.remove(id);
                }
            }
            "CHANNEL_RECIPIENT_ADD" | "CHANNEL_RECIPIENT_REMOVE" => {
                let Some(user) = read::<WireUser>(&data["user"]) else {
                    return;
                };
                let id = user.id.clone();
                self.person(user);
                let channel = data["channel_id"].as_str();
                if let Some(channel) = channel.and_then(|c| self.channels.get_mut(c)) {
                    channel.recipient_ids.retain(|other| *other != id);
                    if kind == "CHANNEL_RECIPIENT_ADD" {
                        channel.recipient_ids.push(id);
                    }
                }
            }
            "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE" => {
                if let Some(guild) = guild.and_then(|id| self.guilds.get_mut(id)) {
                    role(&mut guild.roles, &data["role"]);
                }
            }
            "GUILD_ROLE_DELETE" => {
                let role = data["role_id"].as_str();
                if let (Some(guild), Some(role)) =
                    (guild.and_then(|id| self.guilds.get_mut(id)), role)
                {
                    guild.roles.remove(role);
                }
            }
            "GUILD_MEMBER_ADD" | "GUILD_MEMBER_UPDATE" => {
                let Some(id) = guild else { return };
                self.member(id, data, None);
                if kind == "GUILD_MEMBER_ADD" {
                    self.count_members(id, 1);
                }
            }
            "GUILD_MEMBER_REMOVE" => {
                let Some(id) = guild else { return };
                if let Some(user) = data["user"]["id"].as_str() {
                    if let Some(members) = self.members.get_mut(id) {
                        members.remove(user);
                    }
                }
                self.count_members(id, -1);
            }
            "GUILD_MEMBERS_CHUNK" => {
                if let Some(id) = guild {
                    self.members(id, &data["members"]);
                }
            }
            "GUILD_MEMBER_LIST_UPDATE" => {
                let Some(id) = guild else { return };
                if let Some(guild) = self.guilds.get_mut(id) {
                    guild.member_count = data["member_count"].as_u64().or(guild.member_count);
                }
                for op in each(&data["ops"]) {
                    for item in each(&op["items"]).chain([&op["item"]]) {
                        self.member(id, &item["member"], None);
                    }
                }
            }
            "PASSIVE_UPDATE_V2" => {
                let Some(id) = guild else { return };
                self.members(id, &data["updated_members"]);
                self.voices(Some(id), &data["updated_voice_states"]);
                for user in each(&data["removed_voice_states"]).filter_map(Value::as_str) {
                    self.leave(user, Some(id));
                }
            }
            "VOICE_STATE_UPDATE" => {
                if let Some(id) = guild {
                    self.member(id, &data["member"], None);
                }
                self.voice(data, guild);
            }
            "RELATIONSHIP_ADD" | "RELATIONSHIP_UPDATE" => self.relationship(data),
            "RELATIONSHIP_REMOVE" => {
                if let Some(id) = data["id"].as_str() {
                    self.relationships.remove(id);
                }
            }
            "USER_UPDATE" => {
                if let Some(user) = read(data) {
                    self.person(user);
                }
            }
            "MESSAGE_CREATE" | "MESSAGE_UPDATE" => {
                // A webhook's name is whatever its message says it is.
                if !data["webhook_id"].is_null() {
                    return;
                }
                let author = &data["author"];
                if let Some(user) = read(author) {
                    self.person(user);
                }
                if let (Some(id), true) = (guild, data["member"].is_object()) {
                    self.member(id, &data["member"], author["id"].as_str());
                }
            }
            "TYPING_START" => {
                if let Some(id) = guild {
                    self.member(id, &data["member"], None);
                }
            }
            _ => {}
        }
    }
}
