//! Script plugins: what one may ask of Dexcord and the events it is given. The
//! engine that runs the script is `crates/dexjs`.
//!
//! A script never sees a Gateway frame. Dexcord reads the frame, gives the
//! script the fields of the event, and applies the answer itself.

mod blocks;
mod events;
pub(crate) mod messages;
mod timers;

use crate::api::{self, Source};
use crate::capability::Permission;
use crate::manifest::PluginManifest;
use crate::permission::{self, PERMISSIONS};
use crate::settings::validate_against_schema;
use crate::storage::Storage;
use dexcore::scene::{Popup, PopupNode, Scene, Slot, SlotItem, SlotPlace, StyleRule, Target};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use timers::Timers;

pub use blocks::Blockable;
use blocks::Blocks;
pub use events::without_kept;
pub(crate) use events::GatewayEvent;
pub(crate) use messages::{keeps, refused_keep, verdict};
pub use messages::{SendAttachment, SendChanges, SendDraft, SendVerdict};

/// Most style rules of one plugin; past it the oldest goes.
const MAX_RULES: usize = 256;
/// Most slots one plugin may have at once.
const MAX_SLOTS: usize = 4;
/// Longest request or answer of a script that is read: parsing takes far more
/// memory than the text, outside the script's own limits.
const MAX_MESSAGE: usize = 64 * 1024;

/// What a script plugin is running with.
#[derive(Debug, Clone)]
pub(crate) struct Script {
    /// The file that runs, by its path in the plugin's folder.
    pub(crate) main: String,
    /// It and the files it can import, by those paths.
    pub(crate) files: BTreeMap<String, String>,
    permissions: Vec<Permission>,
    /// What it is told of itself.
    told: Value,
    /// Its settings, as the types its manifest declares.
    settings: Map<String, Value>,
    /// What it keeps between runs.
    pub(crate) storage: Storage,
    /// Events it has a handler for.
    events: BTreeSet<String>,
    /// Its style rules by the number the engine gave each, oldest first.
    rules: BTreeMap<u64, StyleRule>,
    /// What it has in Discord's rows, by the number of each slot.
    slots: BTreeMap<u64, Slot>,
    menu: Option<Popup>,
    /// What it keeps Discord from sending.
    blocks: Blocks,
    pub(crate) timers: Timers,
}

/// A request from the script.
#[derive(Deserialize)]
#[serde(tag = "name")]
enum Request {
    #[serde(rename = "subscribe")]
    Subscribe { event: String },
    #[serde(rename = "style.add")]
    StyleAdd {
        id: u64,
        target: Target,
        style: Look,
    },
    #[serde(rename = "style.remove")]
    StyleRemove { id: u64 },
    #[serde(rename = "ui.slot")]
    SlotSet {
        id: u64,
        #[serde(default)]
        place: SlotPlace,
        items: Vec<SlotItem>,
    },
    #[serde(rename = "ui.remove")]
    SlotRemove { id: u64 },
    #[serde(rename = "ui.menu")]
    MenuSet {
        opened: u64,
        anchor: u64,
        content: PopupNode,
    },
    #[serde(rename = "ui.menu.close")]
    MenuClose {},
    #[serde(rename = "block.add")]
    BlockAdd { id: u64, what: Blockable },
    #[serde(rename = "block.remove")]
    BlockRemove { id: u64 },
    #[serde(rename = "timer.set")]
    TimerSet {
        id: u64,
        #[serde(default)]
        ms: Option<f64>,
        repeat: bool,
    },
    #[serde(rename = "timer.clear")]
    TimerClear { id: u64 },
    #[serde(rename = "permissions.has")]
    PermissionHeld { permission: String },
    #[serde(rename = "plugin.info")]
    PluginInfo {},
    #[serde(rename = "settings.get")]
    SettingGet { key: String },
    #[serde(rename = "storage.get")]
    StorageGet { key: String },
    #[serde(rename = "storage.set")]
    StorageSet { key: String, value: Value },
    #[serde(rename = "storage.delete")]
    StorageDelete { key: String },
    #[serde(rename = "log")]
    Log { level: u32, text: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Look {
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    background: Option<String>,
}

/// What a request comes to for the host.
pub(crate) enum Effect {
    None,
    /// The value asked for.
    Answer(Value),
    /// What the plugin shows is now this.
    Show(Scene),
    Log {
        level: u32,
        text: String,
        /// Whether it may hold a message and so is not for Dexcord's log.
        private: bool,
    },
}

impl Script {
    pub(crate) fn new(
        main: String,
        files: BTreeMap<String, String>,
        permissions: Vec<Permission>,
        told: Value,
        settings: Map<String, Value>,
        storage: Storage,
    ) -> Self {
        Self {
            main,
            files,
            permissions,
            told,
            settings,
            storage,
            events: BTreeSet::new(),
            rules: BTreeMap::new(),
            slots: BTreeMap::new(),
            menu: None,
            blocks: Blocks::default(),
            timers: Timers::default(),
        }
    }

    /// The same plugin with nothing done yet, for a restart.
    pub(crate) fn fresh(&self) -> Self {
        let mut fresh = Self::new(
            self.main.clone(),
            self.files.clone(),
            self.permissions.clone(),
            self.told.clone(),
            self.settings.clone(),
            self.storage.clone(),
        );
        fresh.timers = self.timers.fresh();
        fresh
    }

    /// Whether it may keep deleted messages on screen.
    pub(crate) fn may_keep(&self) -> bool {
        permission::allows(&self.permissions, Permission::MessagesKeep)
    }

    pub(crate) fn subscribes(&self, event: &str) -> bool {
        self.events.contains(event)
    }

    /// Whether it wants to hear of anything the server tells of.
    pub(crate) fn hears_gateway(&self) -> bool {
        self.events.iter().any(|name| {
            api::event_named(name)
                .is_some_and(|event| matches!(event.source, Source::Gateway { .. }))
        })
    }

    /// Whether it keeps Discord from sending `what`.
    pub(crate) fn blocks(&self, what: Blockable) -> bool {
        self.blocks.hold(what)
    }

    /// Whether it has anything that can be pressed or closed.
    pub(crate) fn has_interface(&self) -> bool {
        !self.slots.is_empty() || self.menu.is_some()
    }

    fn require(&self, permission: Permission) -> Result<(), String> {
        if permission::allows(&self.permissions, permission) {
            Ok(())
        } else {
            Err(format!(
                "this needs the permission \"{}\" in dexcord-plugin.toml",
                permission.name()
            ))
        }
    }

    /// Answer a request, which the script may have made up entirely.
    pub(crate) fn ask(&mut self, request: &str) -> (String, Effect) {
        let answer = if request.len() > MAX_MESSAGE {
            Err("a request is longer than 64 KiB".to_string())
        } else {
            self.read(request).and_then(|request| self.take(request))
        };
        match answer {
            Ok(Effect::Answer(value)) => (json!({ "value": value }).to_string(), Effect::None),
            Ok(effect) => (json!({}).to_string(), effect),
            Err(why) => (json!({ "error": why }).to_string(), Effect::None),
        }
    }

    /// The request in `text`, if the API has it and this plugin may make it.
    fn read(&self, text: &str) -> Result<Request, String> {
        let unread = |why: String| format!("not a request: {why}");
        let value: Value = serde_json::from_str(text).map_err(|e| unread(e.to_string()))?;
        let name = value["name"].as_str().unwrap_or_default();
        let Some(listed) = api::request_named(name) else {
            return Err(unread("there is no such request".to_string()));
        };
        if let Some(permission) = listed.permission {
            self.require(permission)?;
        }
        serde_json::from_value(value).map_err(|e| unread(e.to_string()))
    }

    fn take(&mut self, request: Request) -> Result<Effect, String> {
        match request {
            Request::Subscribe { event } => {
                let Some(listed) = api::event_named(&event) else {
                    return Err(format!("unknown event \"{event}\""));
                };
                if let Some(permission) = listed.permission {
                    self.require(permission)?;
                }
                self.events.insert(event);
                Ok(Effect::None)
            }
            Request::StyleAdd { id, target, style } => {
                let rule = StyleRule {
                    target,
                    hidden: style.hidden,
                    background: style.background,
                };
                let one = Scene {
                    styles: vec![rule.clone()],
                    ..Scene::default()
                };
                one.check().map_err(|e| e.to_string())?;
                self.rules.insert(id, rule);
                while self.rules.len() > MAX_RULES {
                    self.rules.pop_first();
                }
                Ok(Effect::Show(self.scene()))
            }
            Request::StyleRemove { id } => {
                self.rules.remove(&id);
                Ok(Effect::Show(self.scene()))
            }
            Request::SlotSet { id, place, items } => {
                if !self.slots.contains_key(&id) && self.slots.len() >= MAX_SLOTS {
                    return Err("a plugin has at most 4 slots".to_string());
                }
                let slot = Slot { place, items };
                let one = Scene {
                    slots: vec![slot.clone()],
                    ..Scene::default()
                };
                one.check().map_err(|e| e.to_string())?;
                self.slots.insert(id, slot);
                Ok(Effect::Show(self.scene()))
            }
            Request::SlotRemove { id } => {
                self.slots.remove(&id);
                Ok(Effect::Show(self.scene()))
            }
            Request::MenuSet {
                opened,
                anchor,
                content,
            } => {
                let menu = Popup {
                    opened,
                    anchor,
                    content,
                };
                let one = Scene {
                    menu: Some(menu.clone()),
                    ..Scene::default()
                };
                one.check().map_err(|e| e.to_string())?;
                self.menu = Some(menu);
                Ok(Effect::Show(self.scene()))
            }
            Request::MenuClose {} => {
                self.menu = None;
                Ok(Effect::Show(self.scene()))
            }
            Request::BlockAdd { id, what } => {
                self.blocks.add(id, what)?;
                Ok(Effect::None)
            }
            Request::BlockRemove { id } => {
                self.blocks.remove(id);
                Ok(Effect::None)
            }
            Request::TimerSet { id, ms, repeat } => {
                self.timers.add(id, ms, repeat)?;
                Ok(Effect::None)
            }
            Request::TimerClear { id } => {
                self.timers.remove(id);
                Ok(Effect::None)
            }
            Request::PermissionHeld { permission } => {
                let Some(entry) = PERMISSIONS.iter().find(|entry| entry.name == permission) else {
                    return Err(format!("there is no permission \"{permission}\""));
                };
                let held = permission::allows(&self.permissions, entry.permission);
                Ok(Effect::Answer(held.into()))
            }
            Request::PluginInfo {} => Ok(Effect::Answer(self.told.clone())),
            Request::SettingGet { key } => match self.settings.get(&key) {
                Some(value) => Ok(Effect::Answer(value.clone())),
                None => Err(format!(
                    "no setting \"{key}\" is declared in dexcord-plugin.toml"
                )),
            },
            Request::StorageGet { key } => {
                Ok(self.storage.get(&key).map_or(Effect::None, Effect::Answer))
            }
            Request::StorageSet { key, value } => {
                self.storage.set(key, value)?;
                Ok(Effect::None)
            }
            Request::StorageDelete { key } => {
                self.storage.delete(&key);
                Ok(Effect::None)
            }
            Request::Log { level, text } => {
                // Whatever a plugin that reads messages writes may hold one.
                let private = permission::sees_messages(&self.permissions);
                Ok(Effect::Log {
                    level,
                    text,
                    private,
                })
            }
        }
    }

    fn scene(&self) -> Scene {
        Scene {
            styles: self.rules.values().cloned().collect(),
            slots: self.slots.values().cloned().collect(),
            menu: self.menu.clone(),
            ..Scene::default()
        }
    }
}

/// The declared settings of a script plugin with the values in `stored`, which
/// holds them as text; one that is missing or not of its type has its default.
pub(crate) fn typed_settings(
    manifest: &PluginManifest,
    stored: &HashMap<String, String>,
) -> Map<String, Value> {
    let properties = manifest
        .settings_schema
        .as_ref()
        .and_then(|schema| schema["properties"].as_object());
    let value = |key: &str, property: &Value| {
        let stored = stored
            .get(key)
            .and_then(|text| match property["type"].as_str() {
                Some("string") => Some(json!(text)),
                _ => serde_json::from_str(text).ok(),
            });
        stored
            .filter(|value| validate_against_schema(property, value).is_ok())
            .unwrap_or_else(|| property["default"].clone())
    };
    properties
        .into_iter()
        .flatten()
        .map(|(key, property)| (key.clone(), value(key, property)))
        .collect()
}
