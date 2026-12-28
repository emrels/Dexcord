//! What plugins have in the title bar: how much room it needs,
//! where each item lies in the room Discord's layout made for it, and which
//! button a press lands on.

use super::quad::{Hsla, Quad, Rect};
use super::style::{RAISED, TEXT, WHITE};
use super::text::TextPainter;
use dexcore::scene::{PluginScene, SlotItem, UiEvent, TITLE_BAR_SLOT};

/// Height of an item, as of the bar's own buttons.
const HEIGHT: f32 = 24.0;
const GAP: f32 = 4.0;
/// Room left and right of a button's label.
const PADDING: f32 = 8.0;
const SIZE: f32 = 13.0;
/// Widest everything together may be: the bar also holds the channel's name.
/// Items that would not fit are left out.
const MAX_WIDTH: f32 = 320.0;

#[derive(Debug)]
struct Placed {
    plugin: String,
    item: SlotItem,
    /// From the left of the room.
    x: f32,
    width: f32,
}

/// The title bar items of the running plugins, in logical pixels.
#[derive(Debug, Default)]
pub struct Slots {
    items: Vec<Placed>,
    width: f32,
    /// The room in the window, once Discord's layout has made it.
    room: Option<Rect>,
    shown: bool,
    pointer: (f32, f32),
}

impl Slots {
    /// Show what `scenes` hold from now on, in their order.
    pub fn set_scenes(&mut self, scenes: &[PluginScene], text: &TextPainter) {
        self.items.clear();
        self.width = 0.0;
        for scene in scenes {
            for item in scene.slots.iter().flat_map(|slot| &slot.items) {
                let width = match item {
                    SlotItem::Button { label, .. } => {
                        (text.width(label, SIZE).ceil() + 2.0 * PADDING).max(HEIGHT)
                    }
                    SlotItem::Text { text: line } => text.width(line, SIZE).ceil(),
                };
                let gap = if self.items.is_empty() { 0.0 } else { GAP };
                if self.width + gap + width > MAX_WIDTH {
                    continue;
                }
                self.items.push(Placed {
                    plugin: scene.plugin.clone(),
                    item: item.clone(),
                    x: self.width + gap,
                    width,
                });
                self.width += gap + width;
            }
        }
    }

    /// The width to ask Discord's layout for; zero when there is nothing.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Where the layout put the room, or `None` when the bar has none now.
    pub fn place(&mut self, room: Option<Rect>) {
        self.room = room;
    }

    /// What the items cover of the window.
    pub fn area(&self) -> Rect {
        let width = |room: Rect| room.w.min(self.width);
        self.room.map_or_else(Rect::default, |room| {
            let top = room.y + (room.h - HEIGHT) / 2.0;
            Rect::new(room.x, top, width(room), HEIGHT)
        })
    }

    /// Whether the title bar is on screen.
    pub fn set_shown(&mut self, shown: bool) {
        self.shown = shown;
    }

    /// Each item with where it is in the window. Nothing reaches out of the
    /// room, which may still be narrower than asked for just after a change.
    fn placed(&self) -> impl Iterator<Item = (&Placed, Rect)> {
        let room = self.room.filter(|_| self.shown);
        room.into_iter().flat_map(move |room| {
            let top = room.y + (room.h - HEIGHT) / 2.0;
            self.items
                .iter()
                .filter(move |placed| placed.x + placed.width <= room.w + 0.5)
                .map(move |placed| {
                    let area = Rect::new(room.x + placed.x, top, placed.width, HEIGHT);
                    (placed, area)
                })
        })
    }

    /// Where a plugin's button is, while it is on screen.
    pub fn button(&self, plugin: &str, id: u64) -> Option<Rect> {
        self.placed().find_map(|(placed, area)| match placed.item {
            SlotItem::Button { id: other, .. } if other == id && placed.plugin == plugin => {
                Some(area)
            }
            _ => None,
        })
    }

    /// The button a press at this point lands on.
    pub fn click(&self, x: f32, y: f32) -> Option<UiEvent> {
        self.placed().find_map(|(placed, area)| match placed.item {
            SlotItem::Button { id, .. } if area.contains(x, y) => Some(UiEvent {
                plugin: placed.plugin.clone(),
                panel: TITLE_BAR_SLOT.to_string(),
                button: id.to_string(),
            }),
            _ => None,
        })
    }

    /// Follow the pointer. Returns whether a button's highlight changed.
    pub fn pointer_moved(&mut self, x: f32, y: f32) -> bool {
        let before = self.click(self.pointer.0, self.pointer.1);
        self.pointer = (x, y);
        before != self.click(x, y)
    }

    pub fn paint(&self, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let hovered = self.click(self.pointer.0, self.pointer.1);
        for (placed, area) in self.placed() {
            let baseline = area.y + (area.h + SIZE * 0.7) / 2.0;
            match &placed.item {
                SlotItem::Button { id, label } => {
                    let lit = hovered.as_ref().is_some_and(|hovered| {
                        hovered.plugin == placed.plugin && hovered.button == id.to_string()
                    });
                    let background: Hsla = if lit { RAISED.mix(WHITE, 0.15) } else { RAISED };
                    out.push(Quad::fill(area, background).rounded(6.0));
                    let left = area.x + (area.w - text.width(label, SIZE)) / 2.0;
                    text.draw(label, (left, baseline), SIZE, area.w, TEXT, out);
                }
                SlotItem::Text { text: line } => {
                    text.draw(line, (area.x, baseline), SIZE, area.w, TEXT, out);
                }
            }
        }
    }
}
