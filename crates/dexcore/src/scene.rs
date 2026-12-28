//! What plugins ask Dexcord to draw, and the messages that carry it between
//! the proxy, where plugins run, and the native layer inside Discord.

use crate::{DexError, DexResult};
use serde::{Deserialize, Serialize};

mod popup;

use popup::check_node;
pub use popup::{Popup, PopupNode};

/// Longest scene a plugin may hand over, in bytes.
pub const MAX_SCENE_BYTES: usize = 64 * 1024;
const MAX_PANELS: usize = 8;
const MAX_STYLES: usize = 256;
const MAX_SLOTS: usize = 4;
const MAX_SLOT_ITEMS: usize = 8;
/// Longest label in a slot: the places for them are narrow.
const MAX_LABEL: usize = 32;
/// What a press on a button of a slot is reported under, in place of a panel.
pub const TITLE_BAR_SLOT: &str = "titleBar";
/// The same for a button beside the message box.
pub const COMPOSER_SLOT: &str = "composer";
/// What a press inside a plugin's menu is reported under.
pub const MENU_PRESS: &str = "menu";
/// What a menu closed by the user is reported under, with its opening number
/// in place of a button.
pub const MENU_CLOSED: &str = "menuClosed";
const MAX_ITEMS: usize = 256;
const MAX_TEXT: usize = 200;
/// Largest length or offset, in logical pixels.
const MAX_LENGTH: f32 = 8192.0;

/// Everything one plugin wants on screen.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    #[serde(default)]
    pub panels: Vec<Panel>,
    #[serde(default)]
    pub styles: Vec<StyleRule>,
    #[serde(default)]
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub menu: Option<Popup>,
}

/// Where in Discord a slot is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotPlace {
    /// Discord's title bar, after its back and forward arrows.
    #[default]
    #[serde(rename = "titleBar")]
    TitleBar,
    /// The message box, after its own buttons.
    #[serde(rename = "composer")]
    Composer,
}

impl SlotPlace {
    fn is_title_bar(&self) -> bool {
        *self == Self::TitleBar
    }

    /// What a press on a button there is reported under.
    pub fn name(self) -> &'static str {
        match self {
            Self::TitleBar => TITLE_BAR_SLOT,
            Self::Composer => COMPOSER_SLOT,
        }
    }
}

/// Room in one of Discord's rows, holding items side by side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    /// Left out for the title bar, which is all that an older host knows.
    #[serde(default, skip_serializing_if = "SlotPlace::is_title_bar")]
    pub place: SlotPlace,
    pub items: Vec<SlotItem>,
}

/// Something in a slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SlotItem {
    Button { id: u64, label: String },
    Text { text: String },
}

/// What a style rule applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Target {
    /// Every element of Discord's with this name.
    Element(String),
    /// One message on screen, by its id.
    Message(String),
}

/// A change to the look of something of Discord's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyleRule {
    pub target: Target,
    /// Take it out of the window.
    #[serde(default)]
    pub hidden: bool,
    /// `#rrggbb` or `#rrggbbaa`.
    #[serde(default)]
    pub background: Option<String>,
}

/// The corner (or middle) of the window a panel is placed from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
}

/// A rectangle of the window that belongs to a plugin. It takes the mouse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    pub id: String,
    #[serde(default)]
    pub anchor: Anchor,
    /// Distance inwards from the anchor; from the middle for `center`.
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// `#rrggbb` or `#rrggbbaa`; Dexcord's panel color without one.
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub items: Vec<Item>,
}

/// Something drawn inside a panel, placed from the panel's top-left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Item {
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: String,
        #[serde(default)]
        radius: f32,
    },
    Text {
        x: f32,
        y: f32,
        text: String,
        #[serde(default)]
        size: Option<f32>,
        #[serde(default)]
        color: Option<String>,
    },
    Button {
        id: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        label: String,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        radius: f32,
    },
}

impl Scene {
    /// Read a scene from a plugin's JSON, refusing one that is too large or
    /// holds numbers or colors that cannot be drawn.
    pub fn parse(json: &str) -> DexResult<Self> {
        let refuse = |why: &str| Err(DexError::plugin(format!("Scene refused: {why}")));
        if json.len() > MAX_SCENE_BYTES {
            return refuse("longer than 64 KiB");
        }
        let scene: Self = serde_json::from_str(json)
            .map_err(|e| DexError::plugin(format!("Scene refused: {e}")))?;
        scene.check()?;
        Ok(scene)
    }

    /// The limits `parse` puts on a scene, for one that arrives already read.
    pub fn check(&self) -> DexResult<()> {
        let refuse = |why: &str| Err(DexError::plugin(format!("Scene refused: {why}")));
        let scene = self;
        if scene.panels.len() > MAX_PANELS {
            return refuse("more than 8 panels");
        }
        if scene.styles.len() > MAX_STYLES {
            return refuse("more than 256 style rules");
        }
        for rule in &scene.styles {
            match &rule.target {
                Target::Element(name) => check_text(name)?,
                Target::Message(id) if id.parse::<u64>().is_err() => {
                    return refuse("a message id is a number");
                }
                Target::Message(_) => {}
            }
            check_color(rule.background.as_deref())?;
        }
        if scene.slots.len() > MAX_SLOTS {
            return refuse("more than 4 slots");
        }
        for slot in &scene.slots {
            if slot.items.len() > MAX_SLOT_ITEMS {
                return refuse("more than 8 items in a slot");
            }
            for item in &slot.items {
                let (SlotItem::Button { label: text, .. } | SlotItem::Text { text }) = item;
                if text.chars().count() > MAX_LABEL {
                    return refuse("a label in a slot is over 32 characters");
                }
            }
        }
        if let Some(menu) = &scene.menu {
            check_node(&menu.content, 1, &mut 0)?;
        }
        if scene.panels.iter().map(|p| p.items.len()).sum::<usize>() > MAX_ITEMS {
            return refuse("more than 256 items");
        }
        for panel in &scene.panels {
            check_text(&panel.id)?;
            check_numbers(&[panel.x, panel.y, panel.width, panel.height, panel.radius])?;
            check_color(panel.color.as_deref())?;
            for item in &panel.items {
                match item {
                    Item::Rect {
                        x,
                        y,
                        width,
                        height,
                        color,
                        radius,
                    } => {
                        check_numbers(&[*x, *y, *width, *height, *radius])?;
                        check_color(Some(color))?;
                    }
                    Item::Text {
                        x,
                        y,
                        text,
                        size,
                        color,
                    } => {
                        check_numbers(&[*x, *y, size.unwrap_or_default()])?;
                        check_text(text)?;
                        check_color(color.as_deref())?;
                    }
                    Item::Button {
                        id,
                        x,
                        y,
                        width,
                        height,
                        label,
                        color,
                        radius,
                    } => {
                        check_numbers(&[*x, *y, *width, *height, *radius])?;
                        check_text(id)?;
                        check_text(label)?;
                        check_color(color.as_deref())?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn check_text(text: &str) -> DexResult<()> {
    if text.chars().count() > MAX_TEXT {
        return Err(DexError::plugin("Scene refused: text over 200 characters"));
    }
    Ok(())
}

fn check_numbers(numbers: &[f32]) -> DexResult<()> {
    if numbers
        .iter()
        .any(|n| !n.is_finite() || n.abs() > MAX_LENGTH)
    {
        return Err(DexError::plugin("Scene refused: number out of range"));
    }
    Ok(())
}

fn check_color(color: Option<&str>) -> DexResult<()> {
    match color {
        Some(text) if rgba(text).is_none() => Err(DexError::plugin(
            "Scene refused: colors are #rrggbb or #rrggbbaa",
        )),
        _ => Ok(()),
    }
}

/// Red, green, blue and alpha in `0.0..=1.0` of `#rrggbb` or `#rrggbbaa`.
pub fn rgba(color: &str) -> Option<[f32; 4]> {
    let digits = color.strip_prefix('#')?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [1.0; 4];
    for (channel, value) in out.iter_mut().enumerate().take(digits.len() / 2) {
        let byte = u8::from_str_radix(&digits[channel * 2..channel * 2 + 2], 16).ok()?;
        *value = f32::from(byte) / 255.0;
    }
    Some(out)
}

/// One plugin's panels and style rules, as the native layer receives them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginScene {
    pub plugin: String,
    pub panels: Vec<Panel>,
    #[serde(default)]
    pub styles: Vec<StyleRule>,
    #[serde(default)]
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub menu: Option<Popup>,
}

/// A button the user pressed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiEvent {
    pub plugin: String,
    pub panel: String,
    pub button: String,
}

/// One line from the native layer to the proxy.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct UiRequest {
    pub events: Vec<UiEvent>,
}

/// The line the proxy answers with.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct UiReply {
    pub scenes: Vec<PluginScene>,
}

/// The pipe the two talk over, one per Windows user.
pub fn ui_pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\dexcord-ui-{user}")
}
