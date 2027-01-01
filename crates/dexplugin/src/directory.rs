//! What Discord's server has told of users, servers, channels, members, roles,
//! relationships and voice, for plugins that may ask.
//!
//! Only the fields named in [`wire`] are ever read: the same frames
//! carry access tokens, an e-mail address and a phone number.

mod entries;
mod frames;
mod wire;

use crate::script::notices::relationship_name;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Most users, and most members of all servers together, that are kept. Who
/// comes past this is not known until the next sign-in.
const MAX_PEOPLE: usize = 200_000;

/// A lookup a script asks for, by the name of its request.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "name")]
pub enum Lookup {
    #[serde(rename = "users.get")]
    User { id: String },
    #[serde(rename = "users.me")]
    Me {},
    #[serde(rename = "guilds.get")]
    Guild { id: String },
    #[serde(rename = "channels.get")]
    Channel { id: String },
    #[serde(rename = "members.get")]
    Member { guild: String, user: String },
    #[serde(rename = "voice.get")]
    Voice { user: String },
}

#[derive(Debug, Default, Serialize)]
struct User {
    name: String,
    username: String,
    bot: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    avatar: Option<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Guild {
    name: String,
    owner_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    member_count: Option<u64>,
    #[serde(skip)]
    roles: BTreeMap<String, Role>,
}

#[derive(Debug, Default, Serialize)]
struct Role {
    name: String,
    color: u64,
    position: i64,
    /// Discord's permission bits, as text: they do not fit a JavaScript number.
    permissions: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Channel {
    #[serde(rename = "type")]
    kind: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    guild_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    topic: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    owner_id: Option<String>,
    /// Who else is in a direct or group conversation.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    recipient_ids: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Member {
    #[serde(skip_serializing_if = "Option::is_none")]
    nick: Option<String>,
    roles: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    joined_at: Option<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Voice {
    channel_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    guild_id: Option<String>,
    mute: bool,
    deaf: bool,
    self_mute: bool,
    self_deaf: bool,
    video: bool,
    streaming: bool,
}

#[derive(Debug, Default)]
struct Directory {
    /// Whether a sign-in was read since this was last emptied.
    filled: bool,
    me: String,
    users: BTreeMap<String, User>,
    guilds: BTreeMap<String, Guild>,
    channels: BTreeMap<String, Channel>,
    /// By server, then by user.
    members: BTreeMap<String, BTreeMap<String, Member>>,
    /// By user: Discord's kind of relationship.
    relationships: BTreeMap<String, u64>,
    /// By user.
    voice: BTreeMap<String, Voice>,
    /// What came ahead of the next sign-in, which starts from it.
    early: Option<Box<Directory>>,
}

/// How much is known, which can be logged: it holds nobody's name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DirectoryCounts {
    pub users: usize,
    pub guilds: usize,
    pub channels: usize,
    pub members: usize,
}

/// The one directory of a process, shared by who fills it and who asks.
#[derive(Debug, Clone, Default)]
pub struct SharedDirectory(Arc<RwLock<Directory>>);

impl SharedDirectory {
    /// Take in a message of Discord's server, if it is about anything here.
    /// `true` for the one that signs a session in.
    pub fn apply(&self, payload: &str) -> bool {
        frames::apply(self, payload)
    }

    /// The client is signing in: what came ahead of an earlier sign-in that
    /// never followed is no part of this one.
    pub fn signing_in(&self) {
        self.write().early = None;
    }

    /// Forget everything.
    pub fn clear(&self) {
        *self.write() = Directory::default();
    }

    /// Whether it was filled by a sign-in.
    pub fn is_filled(&self) -> bool {
        self.read().filled
    }

    pub fn counts(&self) -> DirectoryCounts {
        let directory = self.read();
        DirectoryCounts {
            users: directory.users.len(),
            guilds: directory.guilds.len(),
            channels: directory.channels.len(),
            members: directory.members.values().map(BTreeMap::len).sum(),
        }
    }

    /// The answer to a script's lookup; `None` for what is not known.
    pub fn look(&self, lookup: &Lookup) -> Option<Value> {
        let directory = self.read();
        match lookup {
            Lookup::User { id } => directory.user(id),
            Lookup::Me {} => directory.user(&directory.me),
            Lookup::Guild { id } => directory.guild(id),
            Lookup::Channel { id } => with(directory.channels.get(id)?, &[("id", id)]),
            Lookup::Member { guild, user } => {
                let member = directory.members.get(guild)?.get(user)?;
                with(member, &[("guildId", guild), ("userId", user)])
            }
            Lookup::Voice { user } => with(directory.voice.get(user)?, &[("userId", user)]),
        }
    }

    fn read(&self) -> RwLockReadGuard<'_, Directory> {
        self.0.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self) -> RwLockWriteGuard<'_, Directory> {
        self.0.write().unwrap_or_else(|e| e.into_inner())
    }
}

/// `entry` as an object, with the ids it is found by.
fn with(entry: &impl Serialize, ids: &[(&str, &String)]) -> Option<Value> {
    let mut value = serde_json::to_value(entry).ok()?;
    for (key, id) in ids {
        value[*key] = json!(id);
    }
    Some(value)
}

impl Directory {
    fn user(&self, id: &String) -> Option<Value> {
        let mut user = with(self.users.get(id)?, &[("id", id)])?;
        let kind = self.relationships.get(id);
        let relationship = kind.and_then(|kind| relationship_name(*kind));
        if let Some(relationship) = relationship {
            user["relationship"] = json!(relationship);
        }
        Some(user)
    }

    fn guild(&self, id: &String) -> Option<Value> {
        let guild = self.guilds.get(id)?;
        let mut answer = with(guild, &[("id", id)])?;
        let mut roles: Vec<Value> = (guild.roles.iter())
            .filter_map(|(id, role)| with(role, &[("id", id)]))
            .collect();
        // The highest first, as Discord lists them.
        roles.sort_by_key(|role| std::cmp::Reverse(role["position"].as_i64()));
        answer["roles"] = json!(roles);
        let channels: Vec<&String> = (self.channels.iter())
            .filter(|(_, channel)| channel.guild_id.as_ref() == Some(id))
            .map(|(channel, _)| channel)
            .collect();
        answer["channelIds"] = json!(channels);
        Some(answer)
    }
}
