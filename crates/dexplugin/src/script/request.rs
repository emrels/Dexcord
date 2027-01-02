//! The requests a script can make, as the engine writes them.

use super::blocks::Blockable;
use crate::directory::Lookup;
use dexcore::scene::{PopupNode, SlotItem, SlotPlace, Target};
use serde::Deserialize;
use serde_json::Value;

/// A request from the script.
#[derive(Deserialize)]
#[serde(tag = "name")]
pub(super) enum Request {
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
    #[serde(rename = "device.copy")]
    DeviceCopy { text: String },
    #[serde(rename = "device.open")]
    DeviceOpen { url: String },
    #[serde(rename = "device.save")]
    DeviceSave { file: String, text: String },
    #[serde(rename = "presence.refresh")]
    PresenceRefresh {},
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
    /// A question about the directory, by its own name.
    #[serde(untagged)]
    Look(Lookup),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Look {
    #[serde(default)]
    pub(super) hidden: bool,
    #[serde(default)]
    pub(super) background: Option<String>,
}
