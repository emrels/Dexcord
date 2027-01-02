//! What the menu is given to show, and what it asks of the host.

use crate::ui::about_page::Details;
use crate::ui::consent::ConsentRequest;
use crate::ui::settings_page::{Setting, SettingValue};

/// A plugin as the menu shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginRow {
    pub name: String,
    pub description: String,
    pub enabled: bool,
    /// Its switch does nothing: the user has not accepted what it asks for.
    pub locked: bool,
    /// Settings the menu offers a page for; none without any.
    pub settings: Vec<Setting>,
    /// What it asks to be allowed, `on` where an optional one is held; `None`
    /// for a plugin that asks for nothing.
    pub access: Option<ConsentRequest>,
    /// What the page about it says; none without anything to say.
    pub details: Details,
}

impl PluginRow {
    /// Whether it has a page of its own to open.
    pub(in crate::ui) fn has_page(&self) -> bool {
        !self.settings.is_empty() || self.access.is_some() || !self.details.is_empty()
    }
}

/// Something the user asked for that the host has to carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    SetEnabled {
        name: String,
        enabled: bool,
    },
    SetSetting {
        plugin: String,
        key: String,
        value: SettingValue,
    },
    /// Index into the names given to [`Menu::with_themes`].
    SetTheme(usize),
    /// Allow a plugin these of what its question showed, and switch it on.
    Allow {
        plugin: String,
        granted: Vec<String>,
    },
    /// The question was answered with no.
    Refuse {
        plugin: String,
    },
    /// An optional permission was switched on the plugin's page.
    SetPermission {
        plugin: String,
        permission: String,
        held: bool,
    },
    /// Take back everything the plugin was allowed.
    Revoke {
        plugin: String,
    },
    /// One of Dexcord's own settings was switched.
    SetPreference {
        key: String,
        on: bool,
    },
}
