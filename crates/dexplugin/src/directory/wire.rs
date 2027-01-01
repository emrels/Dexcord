//! The fields taken from the server's messages. Nothing else of them is read.

use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct WireUser {
    pub(super) id: String,
    pub(super) username: Option<String>,
    pub(super) global_name: Option<String>,
    pub(super) bot: Option<bool>,
    pub(super) avatar: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct WireGuild {
    pub(super) name: Option<String>,
    pub(super) owner_id: Option<String>,
    pub(super) icon: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct WireRole {
    pub(super) id: String,
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) color: u64,
    #[serde(default)]
    pub(super) position: i64,
    #[serde(default)]
    pub(super) permissions: String,
}

#[derive(Deserialize)]
pub(super) struct WireChannel {
    pub(super) id: String,
    #[serde(rename = "type", default)]
    pub(super) kind: u64,
    pub(super) guild_id: Option<String>,
    pub(super) name: Option<String>,
    pub(super) topic: Option<String>,
    pub(super) parent_id: Option<String>,
    pub(super) position: Option<i64>,
    pub(super) owner_id: Option<String>,
    pub(super) recipient_ids: Option<Vec<String>>,
    pub(super) recipients: Option<Vec<WireUser>>,
}

#[derive(Deserialize)]
pub(super) struct WireMember {
    pub(super) user: Option<WireUser>,
    pub(super) user_id: Option<String>,
    pub(super) nick: Option<String>,
    #[serde(default)]
    pub(super) roles: Vec<String>,
    pub(super) joined_at: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct WireVoice {
    pub(super) user_id: String,
    pub(super) channel_id: Option<String>,
    pub(super) guild_id: Option<String>,
    #[serde(default)]
    pub(super) mute: bool,
    #[serde(default)]
    pub(super) deaf: bool,
    #[serde(default)]
    pub(super) self_mute: bool,
    #[serde(default)]
    pub(super) self_deaf: bool,
    #[serde(default)]
    pub(super) self_video: bool,
    #[serde(default)]
    pub(super) self_stream: bool,
}

#[derive(Deserialize)]
pub(super) struct WireRelationship {
    pub(super) id: String,
    #[serde(rename = "type")]
    pub(super) kind: u64,
    pub(super) user: Option<WireUser>,
}
