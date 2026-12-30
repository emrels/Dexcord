//! What a script plugin can ask of Dexcord, in one table: the events and the
//! requests behind the members of `dx`, each with the permission it needs.
//!
//! The host refuses what is not listed here or not permitted. Tests keep
//! `api/dexcord.d.ts`, the engine's prelude and the guide in step with it.

use crate::capability::Permission;

/// An event `dx.on` takes.
#[derive(Debug, Clone, Copy)]
pub struct Event {
    pub name: &'static str,
    pub permission: Permission,
}

/// A request the engine makes for a member of `dx`.
#[derive(Debug, Clone, Copy)]
pub struct Request {
    pub name: &'static str,
    /// `None` for what every plugin may do. `subscribe` needs the permission
    /// of the event it names.
    pub permission: Option<Permission>,
}

const fn event(name: &'static str, permission: Permission) -> Event {
    Event { name, permission }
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
    event("messageCreate", Permission::MessagesRead),
    event("messageUpdate", Permission::MessagesRead),
    event("messageDelete", Permission::MessagesRead),
    event("messageSend", Permission::Outgoing),
];

pub const REQUESTS: &[Request] = &[
    free("subscribe"),
    needs("style.add", Permission::Appearance),
    needs("style.remove", Permission::Appearance),
    needs("ui.slot", Permission::Interface),
    needs("ui.remove", Permission::Interface),
    needs("ui.menu", Permission::Interface),
    needs("ui.menu.close", Permission::Interface),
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
