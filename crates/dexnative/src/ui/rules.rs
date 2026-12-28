//! Plugins' style rules, written over the styles GPUI computes for Discord's
//! own elements.

use dexcore::scene::{rgba, PluginScene, StyleRule, Target};
use std::collections::HashMap;

/// Size of GPUI's `Style` in the verified build.
pub const STYLE_SIZE: usize = 0x278;
/// Offset of `display`, and its value for `none`.
pub const DISPLAY: usize = 0x26f;
pub const DISPLAY_NONE: u8 = 3;
/// Offset of `Option<Background>`: the kind, the colour space (2 when there is
/// no background), then hue, saturation, lightness and alpha.
pub const BACKGROUND: usize = 0x170;
const BACKGROUND_SIZE: usize = 0x48;
const NO_BACKGROUND: u32 = 2;
/// The element a message is drawn in; its id carries the message's.
const MESSAGE: &str = "msg";
/// Size of GPUI's `ElementId`.
pub const ID_SIZE: usize = 40;

/// Where the name in an element's id is.
#[derive(Debug, PartialEq, Eq)]
pub enum Name<'a> {
    /// In the id itself, as GPUI keeps a name of up to 23 bytes that was made
    /// while running.
    Inline(&'a str),
    /// Elsewhere: text that was written into Discord.
    Static { address: usize, length: usize },
}

/// The name in an `ElementId` or `Option<ElementId>` of the verified build, and
/// the number the id carries if any. Ids of other kinds have no name.
pub fn name_in_id(id: &[u8; ID_SIZE]) -> Option<(Name<'_>, Option<u64>)> {
    let word = |at: usize| {
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&id[at..at + 8]);
        u64::from_le_bytes(bytes)
    };
    // `ElementId::Name` is 2, `ElementId::NamedInteger` 5; no id is neither.
    let (at, number) = match id[0] {
        2 => (8, None),
        5 => (16, Some(word(8))),
        _ => return None,
    };
    // The name begins with its own tag: its length when inline, 24 when static.
    let name = match usize::from(id[at]) {
        length @ 1..=23 => Name::Inline(std::str::from_utf8(&id[at + 1..at + 1 + length]).ok()?),
        24 => Name::Static {
            address: word(at + 8) as usize,
            length: word(at + 16) as usize,
        },
        // A longer name made while running is on the heap, and is not followed.
        _ => return None,
    };
    Some((name, number))
}

/// What the rules say about one element.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Look {
    pub hidden: bool,
    /// Hue, saturation, lightness and alpha, as GPUI keeps colours.
    pub background: Option<[f32; 4]>,
}

impl Look {
    /// Add `other` on top: what it sets wins.
    fn then(&mut self, other: Look) {
        self.hidden |= other.hidden;
        self.background = other.background.or(self.background);
    }

    /// Write over a computed style. Returns `false`, having changed nothing,
    /// when the style does not look as it did on the verified build.
    pub fn apply(self, style: &mut [u8; STYLE_SIZE]) -> bool {
        let space = u32::from_le_bytes([
            style[BACKGROUND + 4],
            style[BACKGROUND + 5],
            style[BACKGROUND + 6],
            style[BACKGROUND + 7],
        ]);
        if style[DISPLAY] > DISPLAY_NONE || space > NO_BACKGROUND {
            return false;
        }
        if self.hidden {
            style[DISPLAY] = DISPLAY_NONE;
        }
        if let Some(colour) = self.background {
            // A solid colour in sRGB: both words are zero, as is all that only
            // gradients and patterns use.
            let background = &mut style[BACKGROUND..BACKGROUND + BACKGROUND_SIZE];
            background.fill(0);
            for (index, value) in colour.iter().enumerate() {
                let at = 8 + 4 * index;
                background[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        true
    }
}

/// Every running plugin's rules, ready to be looked up while a frame is made.
#[derive(Debug, Default, PartialEq)]
pub struct Rules {
    elements: HashMap<String, Look>,
    messages: HashMap<u64, Look>,
}

impl Rules {
    /// Gather the rules of `scenes`. Plugins count in the order of their names,
    /// so where two set the same thing the later name wins.
    pub fn new(scenes: &[PluginScene]) -> Self {
        let mut ordered: Vec<&PluginScene> = scenes.iter().collect();
        ordered.sort_by(|a, b| a.plugin.cmp(&b.plugin));
        let mut rules = Self::default();
        for rule in ordered.iter().flat_map(|scene| &scene.styles) {
            rules.add(rule);
        }
        rules
    }

    fn add(&mut self, rule: &StyleRule) {
        let look = Look {
            hidden: rule.hidden,
            background: rule.background.as_deref().and_then(rgba).map(hsla),
        };
        match &rule.target {
            Target::Element(name) => self.elements.entry(name.clone()).or_default().then(look),
            Target::Message(id) => {
                if let Ok(id) = id.parse() {
                    self.messages.entry(id).or_default().then(look);
                }
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty() && self.messages.is_empty()
    }

    /// The look of the element called `name`, whose id may hold a number.
    pub fn look(&self, name: &str, number: Option<u64>) -> Option<Look> {
        let element = self.elements.get(name).copied();
        let message = number
            .filter(|_| name == MESSAGE)
            .and_then(|id| self.messages.get(&id).copied());
        match (element, message) {
            (Some(mut look), Some(more)) => {
                look.then(more);
                Some(look)
            }
            (element, message) => element.or(message),
        }
    }
}

fn hsla([red, green, blue, alpha]: [f32; 4]) -> [f32; 4] {
    let high = red.max(green).max(blue);
    let low = red.min(green).min(blue);
    let spread = high - low;
    let lightness = (high + low) / 2.0;
    if spread <= f32::EPSILON {
        return [0.0, 0.0, lightness, alpha];
    }
    let saturation = spread / (1.0 - (2.0 * lightness - 1.0).abs());
    let sixth = if high == red {
        ((green - blue) / spread).rem_euclid(6.0)
    } else if high == green {
        (blue - red) / spread + 2.0
    } else {
        (red - green) / spread + 4.0
    };
    [sixth / 6.0, saturation, lightness, alpha]
}
