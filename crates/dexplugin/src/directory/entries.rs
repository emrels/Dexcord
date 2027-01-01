//! The entries of the server's messages taken into the directory. Each is read
//! through a type that names the fields it takes; whatever else it holds is left.

use super::wire::{
    WireChannel, WireGuild, WireMember, WireRelationship, WireRole, WireUser, WireVoice,
};
use super::{Channel, Directory, Member, Role, Voice, MAX_PEOPLE};
use serde::Deserialize;
use serde_json::Value;

/// `value` as a `T`, if it is one: an entry that cannot be read is left out, and
/// the rest of its message is still taken.
pub(super) fn read<'a, T: Deserialize<'a>>(value: &'a Value) -> Option<T> {
    T::deserialize(value).ok()
}

pub(super) fn each(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

impl Directory {
    /// A new session: what was known of the one before is gone, but for what
    /// came ahead of this one.
    pub(super) fn sign_in(&mut self, data: &Value) {
        *self = *self.early.take().unwrap_or_default();
        self.filled = true;
        if let Some(me) = read::<WireUser>(&data["user"]) {
            self.me = me.id.clone();
            self.person(me);
        }
        for user in each(&data["users"]).filter_map(read) {
            self.person(user);
        }
        for (index, entry) in each(&data["guilds"]).enumerate() {
            self.server(entry);
            if let Some(id) = entry["id"].as_str() {
                self.members(id, &data["merged_members"][index]);
            }
        }
        for channel in each(&data["private_channels"]) {
            self.channel(channel, None);
        }
        for relationship in each(&data["relationships"]) {
            self.relationship(relationship);
        }
    }

    /// A server, whole or in the parts that changed.
    pub(super) fn server(&mut self, data: &Value) {
        let Some(id) = data["id"].as_str() else {
            return;
        };
        if data["unavailable"] == true {
            return;
        }
        // Newer sign-ins hold what a server is like in `properties`.
        let properties = match &data["properties"] {
            Value::Null => data,
            properties => properties,
        };
        let guild = self.guilds.entry(id.to_string()).or_default();
        if let Some(told) = read::<WireGuild>(properties) {
            if let Some(name) = told.name {
                guild.name = name;
                guild.icon = told.icon;
            }
            guild.owner_id = told.owner_id.unwrap_or(std::mem::take(&mut guild.owner_id));
        }
        guild.member_count = data["member_count"].as_u64().or(guild.member_count);
        if data["roles"].is_array() {
            guild.roles.clear();
            for entry in each(&data["roles"]) {
                role(&mut guild.roles, entry);
            }
        }
        if data["channels"].is_array() {
            (self.channels).retain(|_, channel| channel.guild_id.as_deref() != Some(id));
        }
        let changed = &data["partial_updates"];
        for list in [&data["channels"], &data["threads"], &changed["channels"]] {
            for channel in each(list) {
                self.channel(channel, Some(id));
            }
        }
        for gone in each(&changed["deleted_channel_ids"]).filter_map(Value::as_str) {
            self.channels.remove(gone);
        }
        self.members(id, &data["members"]);
        // A list of them is all of them: who is not on it has left.
        if data["voice_states"].is_array() {
            (self.voice).retain(|_, voice| voice.guild_id.as_deref() != Some(id));
        }
        self.voices(Some(id), &data["voice_states"]);
    }

    pub(super) fn channel(&mut self, data: &Value, guild: Option<&str>) {
        let Some(told) = read::<WireChannel>(data) else {
            return;
        };
        let mut recipient_ids = told.recipient_ids.unwrap_or_default();
        for user in told.recipients.into_iter().flatten() {
            recipient_ids.push(user.id.clone());
            self.person(user);
        }
        let channel = Channel {
            kind: told.kind,
            guild_id: told.guild_id.or_else(|| guild.map(str::to_string)),
            name: told.name,
            topic: told.topic,
            parent_id: told.parent_id,
            position: told.position,
            owner_id: told.owner_id,
            recipient_ids,
        };
        self.channels.insert(told.id, channel);
    }

    pub(super) fn person(&mut self, told: WireUser) {
        // A part of a user that names nobody changes nothing.
        let Some(username) = told.username else {
            return;
        };
        if !self.users.contains_key(&told.id) && self.users.len() >= MAX_PEOPLE {
            return;
        }
        let user = self.users.entry(told.id).or_default();
        user.name = told.global_name.unwrap_or_else(|| username.clone());
        user.username = username;
        user.bot = told.bot.unwrap_or(false);
        user.avatar = told.avatar;
    }

    pub(super) fn members(&mut self, guild: &str, list: &Value) {
        for entry in each(list) {
            self.member(guild, entry, None);
        }
    }

    /// A member of `guild`, whose id `of` gives where the entry itself does not.
    pub(super) fn member(&mut self, guild: &str, data: &Value, of: Option<&str>) {
        let Some(told) = read::<WireMember>(data) else {
            return;
        };
        let user = (told.user.as_ref().map(|u| u.id.clone()))
            .or(told.user_id)
            .or_else(|| of.map(str::to_string));
        let Some(user) = user else {
            return;
        };
        if let Some(person) = told.user {
            self.person(person);
        }
        let known: usize = self.members.values().map(|m| m.len()).sum();
        let members = self.members.entry(guild.to_string()).or_default();
        if !members.contains_key(&user) && known >= MAX_PEOPLE {
            return;
        }
        let member = Member {
            nick: told.nick,
            roles: told.roles,
            joined_at: told.joined_at,
        };
        members.insert(user, member);
    }

    pub(super) fn count_members(&mut self, guild: &str, by: i64) {
        if let Some(guild) = self.guilds.get_mut(guild) {
            guild.member_count = guild.member_count.map(|n| n.saturating_add_signed(by));
        }
    }

    pub(super) fn voices(&mut self, guild: Option<&str>, list: &Value) {
        for entry in each(list) {
            self.voice(entry, guild);
        }
    }

    pub(super) fn voice(&mut self, data: &Value, guild: Option<&str>) {
        let Some(told) = read::<WireVoice>(data) else {
            return;
        };
        let guild = told.guild_id.or_else(|| guild.map(str::to_string));
        let Some(channel_id) = told.channel_id else {
            self.leave(&told.user_id, guild.as_deref());
            return;
        };
        let voice = Voice {
            channel_id,
            guild_id: guild,
            mute: told.mute,
            deaf: told.deaf,
            self_mute: told.self_mute,
            self_deaf: told.self_deaf,
            video: told.self_video,
            streaming: told.self_stream,
        };
        self.voice.insert(told.user_id, voice);
    }

    /// `user` left voice in `guild`; where they are in another, that stands.
    pub(super) fn leave(&mut self, user: &str, guild: Option<&str>) {
        if self
            .voice
            .get(user)
            .is_some_and(|v| v.guild_id.as_deref() == guild)
        {
            self.voice.remove(user);
        }
    }

    pub(super) fn relationship(&mut self, data: &Value) {
        let Some(told) = read::<WireRelationship>(data) else {
            return;
        };
        if let Some(user) = told.user {
            self.person(user);
        }
        self.relationships.insert(told.id, told.kind);
    }
}

pub(super) fn role(roles: &mut std::collections::BTreeMap<String, Role>, data: &Value) {
    if let Some(told) = read::<WireRole>(data) {
        let role = Role {
            name: told.name,
            color: told.color,
            position: told.position,
            permissions: told.permissions,
        };
        roles.insert(told.id, role);
    }
}
