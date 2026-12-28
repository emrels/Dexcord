//! Follows the primitives of a frame to learn which message boxes are on
//! screen, what lies over plugins' items beside them, and the layer to draw
//! those on. As with the title bar, it only looks.
//!
//! A message box is known by where Discord's layout put the row of its own
//! buttons. It is on screen while one of those icons is painted there.

use super::quad::Rect;
use super::titlebar::{covers, COVERING, ICON, IMAGE};

/// Most message boxes at once: a channel's, a thread's and one more.
const MOST: usize = 3;
/// Sizes a button's icon comes in, hovered or not, in logical pixels.
const ICONS: std::ops::RangeInclusive<f32> = 16.0..=24.0;
/// Height of plugins' items there, which may be taller than the room.
const HEIGHT: f32 = 32.0;

/// One message box, in logical pixels, and what a frame showed of it.
#[derive(Debug, Clone, Copy)]
pub struct Composer {
    /// The layout's key of the row, which stays for as long as the box does.
    key: u64,
    row: Rect,
    room: Rect,
    found: bool,
    covered: bool,
    layer: u32,
    anchored: bool,
}

impl Composer {
    /// The room made for plugins' items.
    pub fn room(&self) -> Rect {
        self.room
    }

    /// What plugins' items cover of it.
    pub fn area(&self) -> Rect {
        let top = self.room.y + (self.room.h - HEIGHT) / 2.0;
        Rect::new(self.room.x, top, self.room.w, HEIGHT)
    }

    /// Whether a press on an item would reach it.
    pub fn reachable(&self) -> bool {
        self.found && !self.covered
    }

    /// The layer the items are drawn on, once one of the row's icons is filed.
    pub fn layer(&self) -> Option<u32> {
        self.anchored.then_some(self.layer)
    }

    /// Whether this is one of the icons of the box's own buttons.
    fn is_own_icon(&self, kind: u32, field: &impl Fn(usize) -> f32, scale: f32) -> bool {
        let at = match kind {
            ICON => 0x30,
            IMAGE => 0x38,
            _ => return false,
        };
        let [x, y, w, h] = [0, 4, 8, 12].map(|offset| field(at + offset) / scale);
        let (x, middle) = (x + w / 2.0, y + h / 2.0);
        ICONS.contains(&w)
            && ICONS.contains(&h)
            && (self.row.x..self.row.x + self.row.w).contains(&x)
            && (middle - (self.row.y + self.row.h / 2.0)).abs() <= 4.0
    }
}

/// The message boxes Discord's layout has made room in.
#[derive(Debug, Default)]
pub struct Composers {
    boxes: Vec<Composer>,
    /// Device pixels per logical pixel of the frame being followed.
    scale: f32,
}

impl Composers {
    /// Note where the layout put a row and the room in it.
    pub fn place(&mut self, key: u64, row: Rect, room: Rect) {
        // One that was where this row is now is gone.
        let over = |other: Rect| {
            other.x < row.x + row.w
                && row.x < other.x + other.w
                && other.y < row.y + row.h
                && row.y < other.y + other.h
        };
        self.boxes
            .retain(|known| known.key == key || !over(known.row));
        if let Some(known) = self.boxes.iter_mut().find(|known| known.key == key) {
            (known.row, known.room) = (row, room);
            return;
        }
        if self.boxes.len() == MOST {
            self.boxes.remove(0);
        }
        self.boxes.push(Composer {
            key,
            row,
            room,
            found: false,
            covered: false,
            layer: 0,
            anchored: false,
        });
    }

    /// Forget every box: there is nothing to put in them.
    pub fn clear(&mut self) {
        self.boxes.clear();
    }

    /// Start following a frame drawn at `scale`.
    pub fn begin(&mut self, scale: f32) {
        self.scale = scale;
        for known in &mut self.boxes {
            (known.found, known.covered, known.anchored) = (false, false, false);
            known.layer = 0;
        }
    }

    /// Take the next primitive painted: its kind and its `f32` fields by byte
    /// offset, in painting order.
    pub fn observe(&mut self, kind: u32, field: impl Fn(usize) -> f32) {
        let scale = self.scale;
        for known in &mut self.boxes {
            if known.is_own_icon(kind, &field, scale) {
                known.found = true;
            } else if known.found {
                let area = known.area().scaled(scale);
                known.covered |= covers(area, kind, &field, COVERING, scale);
            }
        }
    }

    /// Take a primitive GPUI has put on a layer.
    pub fn filed(&mut self, kind: u32, order: u32, field: impl Fn(usize) -> f32) {
        let scale = self.scale;
        for known in &mut self.boxes {
            if known.anchored {
                continue;
            }
            if known.is_own_icon(kind, &field, scale) {
                known.anchored = true;
            } else if !covers(known.area().scaled(scale), kind, &field, 0.0, scale) {
                continue;
            }
            // What was painted before the row's icons is the box itself.
            known.layer = known.layer.max(order);
        }
    }

    /// Forget the boxes the frame did not show, and give those it did.
    pub fn finish(&mut self) -> &[Composer] {
        self.boxes.retain(|known| known.found);
        &self.boxes
    }
}
