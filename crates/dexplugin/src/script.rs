//! Script plugins: what one may ask of Dexcord and the events it is given. The
//! engine that runs the script is `crates/dexjs`.
//!
//! A script never sees a Gateway frame. Dexcord reads the frame, gives the
//! script the fields of the event, and applies the answer itself.

use crate::capability::Permission;
use crate::manifest::PluginManifest;
use crate::settings::validate_against_schema;
use crate::storage::Storage;
use dexcore::scene::{Popup, PopupNode, Scene, Slot, SlotItem, SlotPlace, StyleRule, Target};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Most style rules of one plugin; past it the oldest goes.
const MAX_RULES: usize = 256;
/// Most slots one plugin may have at once.
const MAX_SLOTS: usize = 4;
/// Longest request or answer of a script that is read: parsing takes far more
/// memory than the text, outside the script's own limits.
const MAX_MESSAGE: usize = 64 * 1024;
/// Milliseconds since 1970 at which Discord's ids start counting.
const DISCORD_EPOCH: u64 = 1_420_070_400_000;

/// What a script plugin is running with.
#[derive(Debug, Clone)]
pub(crate) struct Script {
    pub(crate) source: String,
    /// Whether the file is TypeScript.
    pub(crate) typed: bool,
    permissions: Vec<Permission>,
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
    },
}

impl Script {
    pub(crate) fn new(
        source: String,
        typed: bool,
        permissions: Vec<Permission>,
        settings: Map<String, Value>,
        storage: Storage,
    ) -> Self {
        Self {
            source,
            typed,
            permissions,
            settings,
            storage,
            events: BTreeSet::new(),
            rules: BTreeMap::new(),
            slots: BTreeMap::new(),
            menu: None,
        }
    }

    /// The same plugin with nothing done yet, for a restart.
    pub(crate) fn fresh(&self) -> Self {
        Self::new(
            self.source.clone(),
            self.typed,
            self.permissions.clone(),
            self.settings.clone(),
            self.storage.clone(),
        )
    }

    pub(crate) fn subscribes(&self, event: &str) -> bool {
        self.events.contains(event)
    }

    /// Whether it wants to hear of messages the server tells of.
    pub(crate) fn reads_messages(&self) -> bool {
        self.events.iter().any(|event| event != "messageSend")
    }

    /// Whether it has anything that can be pressed or closed.
    pub(crate) fn has_interface(&self) -> bool {
        !self.slots.is_empty() || self.menu.is_some()
    }

    fn require(&self, permission: Permission) -> Result<(), String> {
        if self.permissions.contains(&permission) {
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
            serde_json::from_str(request)
                .map_err(|e| format!("not a request: {e}"))
                .and_then(|request| self.take(request))
        };
        match answer {
            Ok(Effect::Answer(value)) => (json!({ "value": value }).to_string(), Effect::None),
            Ok(effect) => (json!({}).to_string(), effect),
            Err(why) => (json!({ "error": why }).to_string(), Effect::None),
        }
    }

    fn take(&mut self, request: Request) -> Result<Effect, String> {
        match request {
            Request::Subscribe { event } => {
                match event.as_str() {
                    "messageCreate" | "messageUpdate" | "messageDelete" => {
                        self.require(Permission::Messages)?;
                    }
                    "messageSend" => self.require(Permission::Outgoing)?,
                    _ => return Err(format!("unknown event \"{event}\"")),
                }
                self.events.insert(event);
                Ok(Effect::None)
            }
            Request::StyleAdd { id, target, style } => {
                self.require(Permission::Appearance)?;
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
                self.require(Permission::Appearance)?;
                self.rules.remove(&id);
                Ok(Effect::Show(self.scene()))
            }
            Request::SlotSet { id, place, items } => {
                self.require(Permission::Interface)?;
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
                self.require(Permission::Interface)?;
                self.slots.remove(&id);
                Ok(Effect::Show(self.scene()))
            }
            Request::MenuSet {
                opened,
                anchor,
                content,
            } => {
                self.require(Permission::Interface)?;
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
                self.require(Permission::Interface)?;
                self.menu = None;
                Ok(Effect::Show(self.scene()))
            }
            Request::SettingGet { key } => match self.settings.get(&key) {
                Some(value) => Ok(Effect::Answer(value.clone())),
                None => Err(format!(
                    "no setting \"{key}\" is declared in dexcord-plugin.toml"
                )),
            },
            Request::StorageGet { key } => {
                self.require(Permission::Storage)?;
                Ok(self.storage.get(&key).map_or(Effect::None, Effect::Answer))
            }
            Request::StorageSet { key, value } => {
                self.require(Permission::Storage)?;
                self.storage.set(key, value)?;
                Ok(Effect::None)
            }
            Request::StorageDelete { key } => {
                self.require(Permission::Storage)?;
                self.storage.delete(&key);
                Ok(Effect::None)
            }
            Request::Log { level, text } => {
                // Whatever a plugin that reads messages writes may hold one.
                let reads =
                    |p: &Permission| matches!(p, Permission::Messages | Permission::Outgoing);
                if self.permissions.iter().any(reads) {
                    return Ok(Effect::None);
                }
                Ok(Effect::Log { level, text })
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

/// What a plugin made of a message the user is sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendVerdict {
    Unchanged,
    Changed(String),
    Cancelled,
}

/// Read a script's answer to `messageSend`; `None` for one that cannot be read.
pub(crate) fn verdict(answer: &str) -> Option<SendVerdict> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        cancel: bool,
        content: Option<String>,
    }
    if answer.len() > MAX_MESSAGE {
        return None;
    }
    Some(match serde_json::from_str::<Answer>(answer).ok()? {
        Answer { cancel: true, .. } => SendVerdict::Cancelled,
        Answer {
            content: Some(content),
            ..
        } => SendVerdict::Changed(content),
        _ => SendVerdict::Unchanged,
    })
}

/// Whether a script's answer to a deletion keeps the message.
pub(crate) fn keeps(answer: &str) -> bool {
    #[derive(Deserialize)]
    struct Answer {
        keep: bool,
    }
    answer.len() <= MAX_MESSAGE
        && serde_json::from_str::<Answer>(answer).is_ok_and(|answer| answer.keep)
}

/// A Gateway frame that tells of messages.
pub(crate) struct MessageEvent {
    frame: Value,
    /// The API event it is.
    pub(crate) name: &'static str,
}

impl MessageEvent {
    pub(crate) fn parse(payload: &str) -> Option<Self> {
        // Most frames are about something else; do not parse those.
        if !payload.contains("MESSAGE_") {
            return None;
        }
        let frame: Value = serde_json::from_str(payload).ok()?;
        let name = match frame["t"].as_str()? {
            "MESSAGE_CREATE" => "messageCreate",
            // Added previews and pins come the same way, without an edit time.
            "MESSAGE_UPDATE" if frame["d"]["edited_timestamp"].is_string() => "messageUpdate",
            "MESSAGE_DELETE" | "MESSAGE_DELETE_BULK" => "messageDelete",
            _ => return None,
        };
        Some(Self { frame, name })
    }

    /// What handlers are given: once for each message the frame is about, with
    /// the message's id.
    pub(crate) fn data(&self) -> Vec<(String, Value)> {
        let data = &self.frame["d"];
        let place = |id: &str| {
            let mut fields = json!({ "id": id, "channelId": data["channel_id"] });
            if let Some(guild) = data["guild_id"].as_str() {
                fields["guildId"] = json!(guild);
            }
            fields
        };
        if self.name == "messageDelete" {
            let one = data["id"].as_str();
            let many = data["ids"].as_array().into_iter().flatten();
            return one
                .into_iter()
                .chain(many.filter_map(Value::as_str))
                .map(|id| (id.to_string(), place(id)))
                .collect();
        }
        let Some(id) = data["id"].as_str() else {
            return Vec::new();
        };
        let author = &data["author"];
        let mut message = place(id);
        message["author"] = json!({
            "id": author["id"],
            "name": author["global_name"].as_str().or(author["username"].as_str()),
        });
        message["content"] = json!(data["content"].as_str().unwrap_or_default());
        let sent = id.parse::<u64>().map_or(0, |id| (id >> 22) + DISCORD_EPOCH);
        message["sentAt"] = json!(sent);
        let fields = match self.name {
            "messageUpdate" => json!({ "message": message }),
            _ => message,
        };
        vec![(id.to_string(), fields)]
    }

    /// The frame without the deletions of the messages in `kept`: `None` when
    /// it has nothing left to say.
    pub(crate) fn without(mut self, kept: &[String]) -> Option<String> {
        let ids = self.frame["d"]["ids"].as_array_mut()?;
        ids.retain(|id| !id.as_str().is_some_and(|id| kept.iter().any(|k| k == id)));
        (!ids.is_empty()).then(|| self.frame.to_string())
    }
}
