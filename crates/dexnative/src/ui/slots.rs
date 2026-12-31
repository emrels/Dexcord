//! What plugins have in one of Discord's rows, the title bar's or the message
//! box's: how much room it needs, where each item lies in the room Discord's
//! layout made for it, and which button a press lands on.

use super::quad::{Hsla, Quad, Rect};
use super::style::{RAISED, TEXT, WHITE};
use super::text::TextPainter;
use dexcore::scene::{PluginScene, SlotItem, SlotPlace, UiEvent};

const GAP: f32 = 4.0;
/// Room left and right of a button's label.
const PADDING: f32 = 8.0;
const SIZE: f32 = 13.0;

/// How items look in a place.
struct Look {
    /// Height of an item, as of the row's own buttons.
    height: f32,
    corner: f32,
    /// Widest everything together may be: the row holds other things. Items
    /// that would not fit are left out.
    widest: f32,
}

fn look(place: SlotPlace) -> Look {
    match place {
        SlotPlace::TitleBar => Look {
            height: 24.0,
            corner: 6.0,
            widest: 320.0,
        },
        // Narrower: the message box gives up what these take.
        SlotPlace::Composer => Look {
            height: 32.0,
            corner: 8.0,
            widest: 160.0,
        },
    }
}

#[derive(Debug)]
struct Placed {
    plugin: String,
    item: SlotItem,
    /// From the left of the room.
    x: f32,
    width: f32,
}

/// The items the running plugins have in one place, in logical pixels.
#[derive(Debug, Default)]
pub struct Slots {
    place: SlotPlace,
    items: Vec<Placed>,
    width: f32,
    /// The rooms in the window, once Discord's layout has made them: the title
    /// bar has one, and there is one by each message box. With each, whether a
    /// press would reach it: nothing of Discord's lies over it.
    rooms: Vec<(Rect, bool)>,
    shown: bool,
    pointer: (f32, f32),
    /// Where the last press on an item was: with several rooms holding the
    /// same buttons, it tells which one is meant.
    pressed: (f32, f32),
}

impl Slots {
    /// The items of `place`; the default is the title bar.
    pub fn new(place: SlotPlace) -> Self {
        Self {
            place,
            ..Self::default()
        }
    }

    /// Show what `scenes` hold from now on, in their order.
    pub fn set_scenes(&mut self, scenes: &[PluginScene], text: &TextPainter) {
        self.items.clear();
        self.width = 0.0;
        let (place, look) = (self.place, look(self.place));
        for scene in scenes {
            let here = scene.slots.iter().filter(|slot| slot.place == place);
            for item in here.flat_map(|slot| &slot.items) {
                let width = match item {
                    SlotItem::Button { label, .. } => {
                        (text.width(label, SIZE).ceil() + 2.0 * PADDING).max(look.height)
                    }
                    SlotItem::Text { text: line } => text.width(line, SIZE).ceil(),
                };
                let gap = if self.items.is_empty() { 0.0 } else { GAP };
                if self.width + gap + width > look.widest {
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

    /// Where the layout put the room, or `None` when the row has none now.
    pub fn place(&mut self, room: Option<Rect>) {
        self.place_all(room.map(|room| (room, true)));
    }

    /// The same where there can be several, each with whether it is reachable.
    pub fn place_all(&mut self, rooms: impl IntoIterator<Item = (Rect, bool)>) {
        self.rooms.clear();
        self.rooms.extend(rooms);
    }

    /// Whether presses reach the rooms as they are placed now. Items under
    /// something of Discord's, such as a dialog, take none and do not light up.
    pub fn set_reachable(&mut self, reachable: bool) {
        for room in &mut self.rooms {
            room.1 = reachable;
        }
    }

    /// What the items cover of the window, in the first room.
    pub fn area(&self) -> Rect {
        let height = look(self.place).height;
        self.rooms.first().map_or_else(Rect::default, |&(room, _)| {
            let top = room.y + (room.h - height) / 2.0;
            Rect::new(room.x, top, room.w.min(self.width), height)
        })
    }

    /// Whether the rows the items are in are on screen.
    pub fn set_shown(&mut self, shown: bool) {
        self.shown = shown;
    }

    /// Each item with where it is in the window. Nothing reaches out of its
    /// room, which may still be narrower than asked for just after a change.
    fn placed(&self) -> impl Iterator<Item = (&Placed, Rect)> {
        (0..self.rooms.len()).flat_map(|room| self.in_room(room))
    }

    fn in_room(&self, index: usize) -> impl Iterator<Item = (&Placed, Rect)> {
        let height = look(self.place).height;
        let room = self
            .rooms
            .get(index)
            .map(|&(room, _)| room)
            .filter(|_| self.shown);
        room.into_iter().flat_map(move |room| {
            let top = room.y + (room.h - height) / 2.0;
            self.items
                .iter()
                .filter(move |placed| placed.x + placed.width <= room.w + 0.5)
                .map(move |placed| {
                    let area = Rect::new(room.x + placed.x, top, placed.width, height);
                    (placed, area)
                })
        })
    }

    /// Note where an item was pressed.
    pub fn pressed_at(&mut self, x: f32, y: f32) {
        self.pressed = (x, y);
    }

    /// Where a plugin's button is, while it is on screen: of several, the one
    /// nearest the last press.
    pub fn button(&self, plugin: &str, id: u64) -> Option<Rect> {
        let (x, y) = self.pressed;
        let far = |area: &Rect| (area.x - x).powi(2) + (area.y - y).powi(2);
        self.placed()
            .filter_map(|(placed, area)| match placed.item {
                SlotItem::Button { id: other, .. } if other == id && placed.plugin == plugin => {
                    Some(area)
                }
                _ => None,
            })
            .min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// The button a press at this point lands on.
    pub fn click(&self, x: f32, y: f32) -> Option<UiEvent> {
        (0..self.rooms.len())
            .filter(|&room| self.rooms[room].1)
            .flat_map(|room| self.in_room(room))
            .find_map(|(placed, area)| match placed.item {
                SlotItem::Button { id, .. } if area.contains(x, y) => Some(UiEvent {
                    plugin: placed.plugin.clone(),
                    panel: self.place.name().to_string(),
                    button: id.to_string(),
                }),
                _ => None,
            })
    }

    /// Follow the pointer. Returns whether what it is on changed.
    pub fn pointer_moved(&mut self, x: f32, y: f32) -> bool {
        let before = self.under_pointer().map(|(_, area)| area);
        self.pointer = (x, y);
        before != self.under_pointer().map(|(_, area)| area)
    }

    /// The item under the pointer, buttons and texts alike, with its plugin.
    /// None under something of Discord's.
    pub fn under_pointer(&self) -> Option<(&str, Rect)> {
        let (x, y) = self.pointer;
        (0..self.rooms.len())
            .filter(|&room| self.rooms[room].1)
            .flat_map(|room| self.in_room(room))
            .find(|(_, area)| area.contains(x, y))
            .map(|(placed, area)| (placed.plugin.as_str(), area))
    }

    /// Draw the items of one room; rooms are numbered as they were placed.
    pub fn paint_room(&self, room: usize, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let corner = look(self.place).corner;
        let hovered = self.click(self.pointer.0, self.pointer.1);
        for (placed, area) in self.in_room(room) {
            let baseline = area.y + (area.h + SIZE * 0.7) / 2.0;
            match &placed.item {
                SlotItem::Button { id, label } => {
                    let lit = hovered.as_ref().is_some_and(|hovered| {
                        hovered.plugin == placed.plugin && hovered.button == id.to_string()
                    });
                    let background: Hsla = if lit { RAISED.mix(WHITE, 0.15) } else { RAISED };
                    out.push(Quad::fill(area, background).rounded(corner));
                    let left = area.x + (area.w - text.width(label, SIZE)) / 2.0;
                    text.draw(label, (left, baseline), SIZE, area.w, TEXT, out);
                }
                SlotItem::Text { text: line } => {
                    text.draw(line, (area.x, baseline), SIZE, area.w, TEXT, out);
                }
            }
        }
    }

    pub fn paint(&self, text: &mut TextPainter, out: &mut Vec<Quad>) {
        for room in 0..self.rooms.len() {
            self.paint_room(room, text, out);
        }
    }
}
