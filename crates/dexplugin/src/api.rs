//! What a script plugin can ask of Dexcord, in one table: the events and the
//! requests behind the members of `dx`, each with the permission it needs.
//!
//! The host refuses what is not listed here or not permitted. Tests keep
//! `api/dexcord.d.ts`, the engine's prelude and the guide in step with it.

use crate::capability::Permission;
use crate::script::messages::{created, deleted, updated};
use crate::script::notices::{
    channel, member, presence, reaction_added, reaction_removed, relationship, server, typing,
    voice,
};
use serde_json::Value;

/// The version of the API described here, as `api` in a manifest names it.
/// Within a version things are only added: removing one, or changing what it
/// does, makes a new version.
pub const SCRIPT_API: u32 = 2;

/// What a manifest without `api` is written for. It never moves.
const ASSUMED_API: u32 = 2;

/// Why a script plugin written for API `declared` cannot run here, if it
/// cannot.
pub fn refusal(declared: Option<u32>) -> Option<String> {
    let wanted = declared.unwrap_or(ASSUMED_API);
    if wanted == SCRIPT_API {
        return None;
    }
    let advice = if wanted > SCRIPT_API {
        "update Dexcord"
    } else {
        "the plugin needs an update"
    };
    Some(format!(
        "written for script API {wanted}, this Dexcord has {SCRIPT_API}: {advice}"
    ))
}

/// An event `dx.on` takes.
#[derive(Debug, Clone, Copy)]
pub struct Event {
    pub name: &'static str,
    /// `None` for what every plugin may hear.
    pub permission: Option<Permission>,
    pub(crate) source: Source,
}

/// Where an event comes from, and so what it carries and may be answered.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Source {
    /// Gateway frames of these types from the server. `read` gives, for each
    /// thing a frame tells of, its id and what handlers are given. `keeps`
    /// says whether a handler may answer that the thing is to stay.
    Gateway {
        frames: &'static [&'static str],
        read: Reader,
        keeps: bool,
    },
    /// What goes out for the user: a handler may change it, and stop a message.
    Outgoing,
    /// A message or a name on its way to this client: a handler may change how
    /// it looks.
    View,
    /// Dexcord itself: nothing is answered.
    Dexcord,
}

/// Reads the `d` of a frame into what handlers are given.
pub(crate) type Reader = fn(&Value) -> Vec<(String, Value)>;

/// A request the engine makes for a member of `dx`.
#[derive(Debug, Clone, Copy)]
pub struct Request {
    pub name: &'static str,
    /// `None` for what every plugin may do. `subscribe` needs the permission
    /// of the event it names.
    pub permission: Option<Permission>,
}

const fn event(name: &'static str, permission: Permission, source: Source) -> Event {
    Event {
        name,
        permission: Some(permission),
        source,
    }
}

const fn gateway(frames: &'static [&'static str], read: Reader) -> Source {
    Source::Gateway {
        frames,
        read,
        keeps: false,
    }
}

const fn free(name: &'static str) -> Request {
    Request {
        name,
        permission: None,
    }
}

const fn needs(name: &'static str, permission: Permission) -> Request {
    Request {
        name,
        permission: Some(permission),
    }
}

pub const EVENTS: &[Event] = &[
    event(
        "messageCreate",
        Permission::MessagesRead,
        gateway(&["MESSAGE_CREATE"], created),
    ),
    event(
        "messageUpdate",
        Permission::MessagesRead,
        gateway(&["MESSAGE_UPDATE"], updated),
    ),
    event(
        "messageDelete",
        Permission::MessagesRead,
        Source::Gateway {
            frames: &["MESSAGE_DELETE", "MESSAGE_DELETE_BULK"],
            read: deleted,
            keeps: true,
        },
    ),
    event(
        "messageReactionAdd",
        Permission::MessagesRead,
        gateway(
            &["MESSAGE_REACTION_ADD", "MESSAGE_REACTION_ADD_MANY"],
            reaction_added,
        ),
    ),
    event(
        "messageReactionRemove",
        Permission::MessagesRead,
        gateway(
            &[
                "MESSAGE_REACTION_REMOVE",
                "MESSAGE_REACTION_REMOVE_EMOJI",
                "MESSAGE_REACTION_REMOVE_ALL",
            ],
            reaction_removed,
        ),
    ),
    event(
        "typingStart",
        Permission::ActivityRead,
        gateway(&["TYPING_START"], typing),
    ),
    event(
        "presenceUpdate",
        Permission::ActivityRead,
        gateway(&["PRESENCE_UPDATE"], presence),
    ),
    event(
        "voiceStateUpdate",
        Permission::Directory,
        gateway(&["VOICE_STATE_UPDATE", "PASSIVE_UPDATE_V2"], voice),
    ),
    event(
        "relationshipAdd",
        Permission::Directory,
        gateway(&["RELATIONSHIP_ADD"], relationship),
    ),
    event(
        "relationshipRemove",
        Permission::Directory,
        gateway(&["RELATIONSHIP_REMOVE"], relationship),
    ),
    event(
        "guildCreate",
        Permission::Directory,
        gateway(&["GUILD_CREATE"], server),
    ),
    event(
        "guildUpdate",
        Permission::Directory,
        gateway(&["GUILD_UPDATE"], server),
    ),
    event(
        "guildDelete",
        Permission::Directory,
        gateway(&["GUILD_DELETE"], server),
    ),
    event(
        "channelCreate",
        Permission::Directory,
        gateway(&["CHANNEL_CREATE", "THREAD_CREATE"], channel),
    ),
    event(
        "channelUpdate",
        Permission::Directory,
        gateway(&["CHANNEL_UPDATE", "THREAD_UPDATE"], channel),
    ),
    event(
        "channelDelete",
        Permission::Directory,
        gateway(&["CHANNEL_DELETE", "THREAD_DELETE"], channel),
    ),
    event(
        "guildMemberAdd",
        Permission::Directory,
        gateway(&["GUILD_MEMBER_ADD"], member),
    ),
    event(
        "guildMemberUpdate",
        Permission::Directory,
        gateway(&["GUILD_MEMBER_UPDATE"], member),
    ),
    event(
        "guildMemberRemove",
        Permission::Directory,
        gateway(&["GUILD_MEMBER_REMOVE"], member),
    ),
    event("messageView", Permission::ViewMessages, Source::View),
    event("userView", Permission::ViewUsers, Source::View),
    event("memberView", Permission::ViewUsers, Source::View),
    event("messageSend", Permission::Outgoing, Source::Outgoing),
    event("presenceSend", Permission::Presence, Source::Outgoing),
    Event {
        name: "stop",
        permission: None,
        source: Source::Dexcord,
    },
];

pub const REQUESTS: &[Request] = &[
    free("subscribe"),
    needs("style.add", Permission::Appearance),
    needs("style.remove", Permission::Appearance),
    needs("ui.slot", Permission::Interface),
    needs("ui.remove", Permission::Interface),
    needs("ui.menu", Permission::Interface),
    needs("ui.menu.close", Permission::Interface),
    needs("users.get", Permission::Directory),
    needs("users.me", Permission::Directory),
    needs("guilds.get", Permission::Directory),
    needs("channels.get", Permission::Directory),
    needs("members.get", Permission::Directory),
    needs("voice.get", Permission::Directory),
    needs("block.add", Permission::Block),
    needs("block.remove", Permission::Block),
    needs("device.copy", Permission::DeviceClipboard),
    needs("device.open", Permission::DeviceOpen),
    needs("device.save", Permission::DeviceSave),
    needs("presence.refresh", Permission::Presence),
    free("timer.set"),
    free("timer.clear"),
    free("permissions.has"),
    free("plugin.info"),
    free("settings.get"),
    needs("storage.get", Permission::Storage),
    needs("storage.set", Permission::Storage),
    needs("storage.delete", Permission::Storage),
    free("log"),
];

/// The event called `name`.
pub fn event_named(name: &str) -> Option<&'static Event> {
    EVENTS.iter().find(|event| event.name == name)
}

/// The request called `name`.
pub fn request_named(name: &str) -> Option<&'static Request> {
    REQUESTS.iter().find(|request| request.name == name)
}
