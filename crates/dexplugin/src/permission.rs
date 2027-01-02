//! The permissions a script plugin can ask for, in one table: how much each one
//! risks, what the user is told of it, and which combinations are warned of.

use crate::capability::{Capability, RiskLevel};
use serde::{Deserialize, Serialize};

/// What a script plugin asks for in its manifest, as `dexcord.d.ts` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Permission {
    /// What others are doing: their status and activities, and that they type.
    #[serde(rename = "activity.read")]
    ActivityRead,
    /// Who and where the user knows: servers, channels, people, roles, voice.
    #[serde(rename = "directory")]
    Directory,
    #[serde(rename = "appearance")]
    Appearance,
    #[serde(rename = "interface")]
    Interface,
    /// Everything about messages: reading them and keeping deleted ones.
    #[serde(rename = "messages")]
    Messages,
    #[serde(rename = "messages.read")]
    MessagesRead,
    #[serde(rename = "messages.keep")]
    MessagesKeep,
    /// How messages look to this user, which takes reading them.
    #[serde(rename = "view.messages")]
    ViewMessages,
    /// The names this user sees people by.
    #[serde(rename = "view.users")]
    ViewUsers,
    #[serde(rename = "outgoing")]
    Outgoing,
    /// The status and the activities others see of the user.
    #[serde(rename = "presence")]
    Presence,
    /// Keeping Discord from sending some of what it sends on its own.
    #[serde(rename = "block")]
    Block,
    /// Text put on the clipboard, on a press.
    #[serde(rename = "device.clipboard")]
    DeviceClipboard,
    /// Links opened outside Discord, on a press.
    #[serde(rename = "device.open")]
    DeviceOpen,
    /// Files saved where downloads go, on a press.
    #[serde(rename = "device.save")]
    DeviceSave,
    #[serde(rename = "storage")]
    Storage,
    #[serde(rename = "network")]
    Network,
}

/// One row of the table.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub permission: Permission,
    pub name: &'static str,
    pub risk: RiskLevel,
    /// Completes "this plugin can …".
    pub tells: &'static str,
    /// The part of the host it needs, or `None` while it is not available.
    pub capability: Option<Capability>,
}

/// In the order they are told to the user, the riskiest first.
pub const PERMISSIONS: &[Entry] = &[
    Entry {
        permission: Permission::Outgoing,
        name: "outgoing",
        risk: RiskLevel::Critical,
        tells: "read, change or stop the messages you send, and put what it has seen into them",
        capability: Some(Capability::Rest),
    },
    Entry {
        permission: Permission::Presence,
        name: "presence",
        risk: RiskLevel::Critical,
        tells: "read and change the status and activities others see, and put what it has seen into them",
        capability: Some(Capability::Gateway),
    },
    Entry {
        permission: Permission::ViewMessages,
        name: "view.messages",
        risk: RiskLevel::Critical,
        tells: "read your messages and change how they look to you, so they can seem to say what was never said",
        capability: Some(Capability::Gateway),
    },
    Entry {
        permission: Permission::ViewUsers,
        name: "view.users",
        risk: RiskLevel::Critical,
        tells: "see the names and pictures of the people Discord shows you and change them for you, so anyone can seem to be someone else",
        capability: Some(Capability::Gateway),
    },
    Entry {
        permission: Permission::Network,
        name: "network",
        risk: RiskLevel::High,
        tells: "talk to the internet",
        capability: None,
    },
    Entry {
        permission: Permission::Messages,
        name: "messages",
        risk: RiskLevel::High,
        tells: "read all your messages, direct ones too, and keep deleted ones on screen",
        capability: Some(Capability::Gateway),
    },
    Entry {
        permission: Permission::MessagesRead,
        name: "messages.read",
        risk: RiskLevel::High,
        tells: "read all your messages, direct ones too",
        capability: Some(Capability::Gateway),
    },
    Entry {
        permission: Permission::MessagesKeep,
        name: "messages.keep",
        risk: RiskLevel::High,
        tells: "keep deleted messages on screen",
        capability: Some(Capability::Gateway),
    },
    Entry {
        permission: Permission::ActivityRead,
        name: "activity.read",
        risk: RiskLevel::High,
        tells: "see the status and activities of others, and when they type",
        capability: Some(Capability::Gateway),
    },
    Entry {
        permission: Permission::Directory,
        name: "directory",
        risk: RiskLevel::Medium,
        tells: "see your servers, channels and roles, the people in them, your friends and blocked users, who you message directly and who is in voice",
        capability: Some(Capability::Gateway),
    },
    Entry {
        permission: Permission::DeviceOpen,
        name: "device.open",
        risk: RiskLevel::Medium,
        tells: "open links in your browser or their app when you press its button",
        capability: Some(Capability::Ui),
    },
    Entry {
        permission: Permission::DeviceSave,
        name: "device.save",
        risk: RiskLevel::Medium,
        tells: "ask you where to save a text file when you press its button",
        capability: Some(Capability::Ui),
    },
    Entry {
        permission: Permission::DeviceClipboard,
        name: "device.clipboard",
        risk: RiskLevel::Medium,
        tells: "replace what is on your clipboard when you press its button",
        capability: Some(Capability::Ui),
    },
    Entry {
        permission: Permission::Appearance,
        name: "appearance",
        risk: RiskLevel::Low,
        tells: "change how Discord looks",
        capability: Some(Capability::Ui),
    },
    Entry {
        permission: Permission::Interface,
        name: "interface",
        risk: RiskLevel::Low,
        tells: "add its own buttons and menus",
        capability: Some(Capability::Ui),
    },
    Entry {
        permission: Permission::Block,
        name: "block",
        risk: RiskLevel::Low,
        tells: "stop Discord from showing others that you are typing, and from uploading usage statistics",
        capability: Some(Capability::Rest),
    },
    Entry {
        permission: Permission::Storage,
        name: "storage",
        risk: RiskLevel::Low,
        tells: "keep data on this computer",
        capability: Some(Capability::Storage),
    },
];

impl Permission {
    fn entry(self) -> &'static Entry {
        // A test finds every permission in the table.
        PERMISSIONS
            .iter()
            .find(|entry| entry.permission == self)
            .unwrap_or(&PERMISSIONS[0])
    }

    pub fn name(self) -> &'static str {
        self.entry().name
    }

    pub fn risk(self) -> RiskLevel {
        self.entry().risk
    }

    pub fn tells(self) -> &'static str {
        self.entry().tells
    }

    pub fn capability(self) -> Option<Capability> {
        self.entry().capability
    }

    /// Whether asking for this one is also asking for `other`: an area holds
    /// its actions.
    pub fn includes(self, other: Permission) -> bool {
        self == other
            || (self == Permission::Messages
                && matches!(other, Permission::MessagesRead | Permission::MessagesKeep))
    }

    /// Whether the two share anything: one is the other, or holds it.
    pub fn overlaps(self, other: Permission) -> bool {
        self.includes(other) || other.includes(self)
    }
}

/// Whether a plugin holding `held` may do what `wanted` allows.
pub fn allows(held: &[Permission], wanted: Permission) -> bool {
    // An area is also held action by action.
    let by_actions = wanted == Permission::Messages
        && allows(held, Permission::MessagesRead)
        && allows(held, Permission::MessagesKeep);
    by_actions || held.iter().any(|permission| permission.includes(wanted))
}

/// Drop from `held` what cannot be used: without reading there is nothing to
/// keep.
pub fn prune(held: &mut Vec<Permission>) {
    if !allows(held, Permission::MessagesRead) {
        held.retain(|permission| *permission != Permission::MessagesKeep);
    }
}

/// Take `taken` out of `held`. An area that holds it keeps its other actions.
pub fn take_back(held: &mut Vec<Permission>, taken: Permission) {
    if held.contains(&Permission::Messages) && Permission::Messages.overlaps(taken) {
        held.retain(|permission| *permission != Permission::Messages);
        held.extend([Permission::MessagesRead, Permission::MessagesKeep]);
    }
    held.retain(|permission| !taken.includes(*permission));
    prune(held);
}

/// Whether what a plugin holds lets it see the text of messages.
pub fn sees_messages(held: &[Permission]) -> bool {
    allows(held, Permission::MessagesRead)
        || allows(held, Permission::ViewMessages)
        || allows(held, Permission::Outgoing)
}

/// Whether what a plugin holds lets what it writes out tell of messages or of
/// people.
pub fn knows_private(held: &[Permission]) -> bool {
    sees_messages(held)
        || allows(held, Permission::ViewUsers)
        || allows(held, Permission::Directory)
        || allows(held, Permission::ActivityRead)
}

/// What to warn the user of when permissions add up to more than each one says.
pub fn warnings(held: &[Permission]) -> Vec<&'static str> {
    let mut warnings = Vec::new();
    if sees_messages(held)
        && (allows(held, Permission::Storage) || allows(held, Permission::DeviceSave))
    {
        warnings
            .push("this plugin can read messages and could keep copies of them on this computer");
    }
    if knows_private(held) && allows(held, Permission::DeviceOpen) {
        warnings.push(
            "this plugin knows what is private and could send it to a website when you press its button",
        );
    }
    if sees_messages(held) && allows(held, Permission::Presence) {
        warnings.push(
            "this plugin can read messages and could show them to others as what you are doing",
        );
    }
    if allows(held, Permission::Appearance) && allows(held, Permission::Interface) {
        warnings.push(
            "this plugin can hide parts of Discord and add its own, so it could imitate Discord's warnings",
        );
    }
    warnings
}
