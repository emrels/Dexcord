//! A plugin's menu: which one is open, where it and everything in it lies, and
//! what a press lands on.

use super::menu::TITLE_BAR;
use super::palette::BLURPLE;
use super::quad::{Hsla, Quad, Rect};
use super::style::{PANEL, RAISED, TEXT, TEXT_DIM, TRACK, WHITE};
use super::text::TextPainter;
use dexcore::scene::{
    PluginScene, Popup, PopupNode, UiEvent, COMPOSER_SLOT, MENU_CLOSED, MENU_PRESS, TITLE_BAR_SLOT,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long after a press on its button a plugin may open its menu.
const ASKED: Duration = Duration::from_secs(2);
/// Most quads a menu may put in a frame: they are rebuilt on Discord's UI
/// thread every time.
const MAX_QUADS: usize = 20_000;

/// Height of the line naming the plugin, so that its menu cannot pass for one
/// of Discord's.
const TAG: f32 = 18.0;
/// Room around the content.
const EDGE: f32 = 8.0;
/// Between a menu and its button.
const DROP: f32 = 6.0;
const NARROWEST: f32 = 140.0;
const WIDEST: f32 = 360.0;
const CONTROL: f32 = 24.0;
const LINE: f32 = 18.0;
const DIVIDER: f32 = 9.0;
/// Room left and right of a button's label.
const PADDING: f32 = 8.0;
const SIZE: f32 = 13.0;
const SWITCH: (f32, f32) = (32.0, 18.0);
/// Between a toggle's label and its switch.
const BESIDE: f32 = 12.0;

#[derive(Debug)]
struct Shown {
    plugin: String,
    /// Its button is beside a message box.
    at_box: bool,
    popup: Popup,
    /// Where its button was last seen.
    anchor: Option<Rect>,
    /// Its place in the window and everything in it, once arranged.
    area: Rect,
    items: Vec<(Rect, PopupNode)>,
}

/// The plugins' menu, in logical pixels. One is open at a time.
#[derive(Debug, Default)]
pub struct Popups {
    shown: Option<Shown>,
    /// The latest opening seen of each plugin that has one, so that a menu the
    /// user closed does not come back.
    seen: HashMap<String, u64>,
    /// The last button of a slot the user pressed, which alone may open a menu,
    /// and only once: a plugin cannot put one in the way on its own.
    asked: Option<(String, u64, bool, Instant)>,
    pointer: (f32, f32),
}

impl Popups {
    /// Note that the user pressed a plugin's button.
    pub fn pressed(&mut self, press: &UiEvent) {
        if press.panel != TITLE_BAR_SLOT && press.panel != COMPOSER_SLOT {
            return;
        }
        if let Ok(button) = press.button.parse() {
            let at_box = press.panel == COMPOSER_SLOT;
            self.asked = Some((press.plugin.clone(), button, at_box, Instant::now()));
        }
    }

    /// Take the menus `scenes` hold. A newly opened one replaces the one on
    /// screen; returns what to tell the plugin of the replaced one.
    pub fn set_scenes(&mut self, scenes: &[PluginScene]) -> Vec<UiEvent> {
        let mut closed = Vec::new();
        self.seen.retain(|plugin, _| {
            scenes
                .iter()
                .any(|scene| &scene.plugin == plugin && scene.menu.is_some())
        });
        for scene in scenes {
            let Some(popup) = &scene.menu else {
                continue;
            };
            if self.seen.insert(scene.plugin.clone(), popup.opened) == Some(popup.opened) {
                continue;
            }
            let asked = self.asked.as_ref().filter(|(plugin, button, _, at)| {
                plugin == &scene.plugin && *button == popup.anchor && at.elapsed() < ASKED
            });
            // Its plugin is not told, or it could ask again from that.
            let Some(&(_, _, at_box, _)) = asked else {
                continue;
            };
            self.asked = None;
            if let Some(old) = self.shown.take() {
                if old.plugin != scene.plugin {
                    closed.push(closing(&old));
                }
            }
            self.shown = Some(Shown {
                plugin: scene.plugin.clone(),
                at_box,
                popup: popup.clone(),
                anchor: None,
                area: Rect::default(),
                items: Vec::new(),
            });
        }
        // Bring the one on screen up to date, or drop it if its plugin did.
        self.shown = self.shown.take().and_then(|mut shown| {
            let popup = scenes
                .iter()
                .find(|scene| scene.plugin == shown.plugin)
                .and_then(|scene| scene.menu.as_ref())
                .filter(|popup| popup.opened == shown.popup.opened)?;
            shown.popup = popup.clone();
            Some(shown)
        });
        closed
    }

    /// The plugin and button the open menu belongs beside.
    pub fn anchor(&self) -> Option<(&str, u64)> {
        let shown = self.shown.as_ref()?;
        Some((&shown.plugin, shown.popup.anchor))
    }

    /// Whether the open menu hangs from a button beside a message box.
    pub fn hangs_at_box(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.at_box)
    }

    /// Lay the open menu out beside `anchor` in a window of `view` pixels.
    /// Without one it stays where its button was.
    pub fn arrange(&mut self, anchor: Option<Rect>, view: (f32, f32), text: &TextPainter) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        shown.anchor = anchor.or(shown.anchor);
        shown.items.clear();
        shown.area = Rect::default();
        let Some(anchor) = shown.anchor else {
            return;
        };
        let content = measure(&shown.popup.content, text);
        let tag = text.width(&shown.plugin, 11.0);
        let width = (content.0.max(tag) + 2.0 * EDGE)
            .clamp(NARROWEST, WIDEST)
            .min(view.0 - 2.0 * EDGE);
        let height = (content.1 + TAG + 2.0 * EDGE).min(view.1 - TITLE_BAR - EDGE);
        let x = anchor.x.min(view.0 - width - EDGE).max(EDGE);
        // Under its button, or over it where the window ends too soon, as at
        // the message box.
        let under = anchor.y + anchor.h + DROP;
        let over = anchor.y - DROP - height;
        let y = if under + height > view.1 && over >= TITLE_BAR {
            over
        } else {
            under.min(view.1 - height).max(TITLE_BAR)
        };
        shown.area = Rect::new(x, y, width.max(0.0), height.max(0.0));
        let inner = Rect::new(x + EDGE, y + TAG + EDGE, width - 2.0 * EDGE, content.1);
        place(&shown.popup.content, inner, text, &mut shown.items);
    }

    /// Whether a menu is on screen.
    pub fn is_open(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.area.w > 0.0)
    }

    /// Whether this point is the open menu's.
    pub fn captures(&self, x: f32, y: f32) -> bool {
        self.is_open()
            && self
                .shown
                .as_ref()
                .is_some_and(|shown| shown.area.contains(x, y))
    }

    /// The button or toggle a press at this point lands on.
    pub fn click(&self, x: f32, y: f32) -> Option<UiEvent> {
        let shown = self.shown.as_ref().filter(|_| self.captures(x, y))?;
        shown.items.iter().find_map(|(area, node)| match node {
            PopupNode::Button { id, .. } | PopupNode::Toggle { id, .. } if area.contains(x, y) => {
                Some(UiEvent {
                    plugin: shown.plugin.clone(),
                    panel: MENU_PRESS.to_string(),
                    button: id.to_string(),
                })
            }
            _ => None,
        })
    }

    /// Close the menu at the user's wish; returns what to tell its plugin.
    pub fn dismiss(&mut self) -> Option<UiEvent> {
        self.shown.take().map(|shown| closing(&shown))
    }

    /// Follow the pointer. Returns whether a highlight changed.
    pub fn pointer_moved(&mut self, x: f32, y: f32) -> bool {
        let before = self.click(self.pointer.0, self.pointer.1);
        self.pointer = (x, y);
        before != self.click(x, y)
    }

    pub fn paint(&self, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let Some(shown) = self.shown.as_ref().filter(|_| self.is_open()) else {
            return;
        };
        let hovered = self.click(self.pointer.0, self.pointer.1);
        let area = shown.area;
        // Opaque: text behind it would show through.
        let solid = Hsla { a: 1.0, ..PANEL };
        out.push(
            Quad::fill(area, solid)
                .rounded(8.0)
                .bordered(1.0, TRACK.fade(0.8)),
        );
        let first = out.len();
        let (right, bottom) = (area.x + area.w, area.y + area.h);
        let at = (area.x + EDGE, area.y + TAG - 3.0);
        text.draw(&shown.plugin, at, 11.0, area.w - 2.0 * EDGE, TEXT_DIM, out);
        for (rect, node) in &shown.items {
            // Nothing is made of what would only be cut off.
            if rect.x >= right || rect.y >= bottom || out.len() - first >= MAX_QUADS {
                continue;
            }
            let seen = rect.w.min(right - rect.x);
            let lit = |id: &u64| {
                hovered
                    .as_ref()
                    .is_some_and(|hovered| hovered.button == id.to_string())
            };
            let baseline = rect.y + (rect.h + SIZE * 0.7) / 2.0;
            match node {
                PopupNode::Text { text: line } => {
                    text.draw(line, (rect.x, baseline), SIZE, seen, TEXT, out);
                }
                PopupNode::Button { id, label } => {
                    let fill = if lit(id) {
                        RAISED.mix(WHITE, 0.15)
                    } else {
                        RAISED
                    };
                    out.push(Quad::fill(*rect, fill).rounded(6.0));
                    let room = (rect.w - text.width(label, SIZE)) / 2.0;
                    let left = rect.x + room.max(PADDING / 2.0);
                    text.draw(label, (left, baseline), SIZE, seen, TEXT, out);
                }
                PopupNode::Toggle { id, label, on } => {
                    if lit(id) {
                        out.push(Quad::fill(*rect, RAISED.fade(0.6)).rounded(6.0));
                    }
                    let room = (rect.w - SWITCH.0 - BESIDE).min(seen);
                    text.draw(label, (rect.x, baseline), SIZE, room, TEXT, out);
                    let track = Rect::new(
                        rect.x + rect.w - SWITCH.0,
                        rect.y + (rect.h - SWITCH.1) / 2.0,
                        SWITCH.0,
                        SWITCH.1,
                    );
                    let lit_track = Hsla::new(BLURPLE, 0.85, 0.65, 1.0);
                    let fill = if *on { lit_track } else { TRACK };
                    out.push(Quad::fill(track, fill).rounded(SWITCH.1 / 2.0));
                    let knob = SWITCH.1 - 4.0;
                    let left = if *on {
                        track.x + track.w - knob - 2.0
                    } else {
                        track.x + 2.0
                    };
                    let knob_at = Rect::new(left, track.y + 2.0, knob, knob);
                    out.push(Quad::fill(knob_at, WHITE).rounded(knob / 2.0));
                }
                PopupNode::Divider {} => {
                    let line = Rect::new(rect.x, rect.y + rect.h / 2.0, rect.w, 1.0);
                    out.push(Quad::fill(line, TRACK));
                }
                PopupNode::Column { .. } | PopupNode::Row { .. } => {}
            }
        }
        for quad in &mut out[first..] {
            quad.clip = Some(area);
        }
    }
}

fn closing(shown: &Shown) -> UiEvent {
    UiEvent {
        plugin: shown.plugin.clone(),
        panel: MENU_CLOSED.to_string(),
        button: shown.popup.opened.to_string(),
    }
}

/// The room a node needs.
fn measure(node: &PopupNode, text: &TextPainter) -> (f32, f32) {
    let line = |line: &str| text.width(line, SIZE).ceil();
    match node {
        PopupNode::Text { text } => (line(text), LINE),
        PopupNode::Button { label, .. } => ((line(label) + 2.0 * PADDING).max(CONTROL), CONTROL),
        PopupNode::Toggle { label, .. } => (line(label) + BESIDE + SWITCH.0, CONTROL),
        PopupNode::Divider {} => (0.0, DIVIDER),
        PopupNode::Column {
            gap,
            padding,
            children,
        } => {
            let (w, h) = children.iter().fold((0.0f32, 0.0f32), |(w, h), child| {
                let size = measure(child, text);
                (w.max(size.0), h + size.1)
            });
            around((w, h + between(*gap, children.len())), *padding)
        }
        PopupNode::Row {
            gap,
            padding,
            children,
        } => {
            let (w, h) = children.iter().fold((0.0f32, 0.0f32), |(w, h), child| {
                let size = measure(child, text);
                (w + size.0, h.max(size.1))
            });
            around((w + between(*gap, children.len()), h), *padding)
        }
    }
}

fn between(gap: Option<f32>, children: usize) -> f32 {
    gap.unwrap_or(0.0) * children.saturating_sub(1) as f32
}

fn around((w, h): (f32, f32), padding: Option<f32>) -> (f32, f32) {
    let both = 2.0 * padding.unwrap_or(0.0);
    (w + both, h + both)
}

/// Put `node` and what it holds into `area`. A column gives its whole width to
/// each child, so that dividers and switches reach across.
fn place(node: &PopupNode, area: Rect, text: &TextPainter, out: &mut Vec<(Rect, PopupNode)>) {
    let (gap, padding, children, column) = match node {
        PopupNode::Column {
            gap,
            padding,
            children,
        } => (gap, padding, children, true),
        PopupNode::Row {
            gap,
            padding,
            children,
        } => (gap, padding, children, false),
        leaf => {
            out.push((area, leaf.clone()));
            return;
        }
    };
    let (gap, padding) = (gap.unwrap_or(0.0), padding.unwrap_or(0.0));
    let (mut x, mut y) = (area.x + padding, area.y + padding);
    for child in children {
        let (w, h) = measure(child, text);
        if column {
            let wide = (area.w - 2.0 * padding).max(0.0);
            place(child, Rect::new(x, y, wide, h), text, out);
            y += h + gap;
        } else {
            place(child, Rect::new(x, y, w, h), text, out);
            x += w + gap;
        }
    }
}
