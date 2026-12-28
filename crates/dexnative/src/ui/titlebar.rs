//! Follows the primitives of a frame to find Discord's title bar and the layer
//! of its help and inbox buttons. The Dexcord button is drawn on that layer, so
//! Discord's own ordering decides what lies over it, as it does for those two.
//! The window's own buttons will not do: Discord keeps them above dialogs.
//!
//! It only looks: GPUI replays cached views by their position in the frame, so
//! adding to or dropping from a frame while it is drawn corrupts later ones.

use super::quad::Rect;

const QUAD: u32 = 3;
const ICON: u32 = 6;
const IMAGE: u32 = 8;
/// How far into the button something may reach without covering it.
const EDGE: f32 = 4.0;
/// Least alpha of a quad that hides what is under it, such as the backdrop of
/// a dialog. Discord washes parts of the window more faintly than this without
/// covering anything in the title bar.
const COVERING: f32 = 0.4;

/// Follows one frame, primitive by primitive, in the order they are painted.
/// Everything is in device pixels; the sizes it looks for grow with the scale.
#[derive(Debug, Clone, Copy, Default)]
pub struct TitleBar {
    scale: f32,
    width: f32,
    button: Rect,
    /// The bar's buttons have been painted in this frame.
    found: bool,
    covered: bool,
    /// Where plugins' items are, and whether something lies over them.
    items: Rect,
    items_covered: bool,
    /// The highest layer under the button so far; once one of the bar's
    /// buttons is filed, the layer the button belongs on.
    layer: u32,
    anchored: bool,
}

impl TitleBar {
    /// Start a frame of a window `width` pixels wide with the button at `button`.
    pub fn new(width: f32, button: Rect) -> Self {
        Self {
            scale: 1.0,
            width,
            button,
            found: false,
            covered: false,
            items: Rect::default(),
            items_covered: false,
            layer: 0,
            anchored: false,
        }
    }

    /// Look for a bar drawn at `scale` device pixels per logical pixel.
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Also watch what lies over `items`, where plugins' buttons are.
    pub fn with_items(mut self, items: Rect) -> Self {
        self.items = items;
        self
    }

    /// Whether a press on a plugin's button would reach it.
    pub fn items_reachable(&self) -> bool {
        self.found && !self.items_covered
    }

    /// Whether the bar is there.
    pub fn shown(&self) -> bool {
        self.found
    }

    /// Whether a press on the button would reach it: the bar is there and
    /// nothing lies over the button.
    pub fn reachable(&self) -> bool {
        self.found && !self.covered
    }

    /// The layer the button is drawn on, once a button of the bar is filed.
    pub fn layer(&self) -> Option<u32> {
        self.anchored.then_some(self.layer)
    }

    /// Take the next primitive painted: its kind and its `f32` fields by byte
    /// offset. Every primitive comes through here, in painting order.
    pub fn observe(&mut self, kind: u32, field: impl Fn(usize) -> f32) {
        if kind == ICON {
            self.found |= self.is_bar_button(&field);
        } else if self.found {
            self.covered |= self.covers(self.button, kind, &field, COVERING);
            self.items_covered |= self.covers(self.items, kind, &field, COVERING);
        }
    }

    /// Take a primitive GPUI has put on a layer. Those of some groups, such as
    /// a dialog's, get theirs only after the frame is painted.
    pub fn filed(&mut self, kind: u32, order: u32, field: impl Fn(usize) -> f32) {
        if self.anchored {
            return;
        }
        if kind == ICON && self.is_bar_button(&field) {
            self.anchored = true;
        } else if !self.covers(self.button, kind, &field, 0.0) {
            return;
        }
        // What was painted before the bar's buttons is the bar itself.
        self.layer = self.layer.max(order);
    }

    /// Help and inbox are the 18 pixel icons just left of the window's own
    /// buttons. Other icons reach that corner too, such as those over a full
    /// screen stream.
    fn is_bar_button(&self, field: &impl Fn(usize) -> f32) -> bool {
        let icon = Rect::new(field(0x30), field(0x34), field(0x38), field(0x3c));
        let scale = self.scale;
        icon.x >= self.width - 200.0 * scale
            && icon.x + icon.w <= self.width - 100.0 * scale
            && icon.y + icon.h <= 32.0 * scale
            && (16.0 * scale..=20.0 * scale).contains(&icon.w)
    }

    /// Whether this is a quad at least `alpha` opaque, or an image, lying over
    /// `place`.
    fn covers(&self, place: Rect, kind: u32, field: &impl Fn(usize) -> f32, alpha: f32) -> bool {
        let rect = |at: usize| Rect::new(field(at), field(at + 4), field(at + 8), field(at + 12));
        match kind {
            QUAD => {
                // Solid background alpha, or that of either gradient stop.
                let gradient = field(0x30).to_bits() != 0;
                let opacity = if gradient {
                    field(0x58).max(field(0x6c))
                } else {
                    field(0x44)
                };
                opacity >= alpha && self.over(place, rect(0x10), rect(0x20))
            }
            IMAGE => self.over(place, rect(0x38), rect(0x48)),
            _ => false,
        }
    }

    /// Whether a primitive with these bounds and content mask reaches over
    /// `place`.
    fn over(&self, place: Rect, bounds: Rect, mask: Rect) -> bool {
        // A window's own masks never start outside it. One that does belongs
        // to a layer drawn with coordinates of its own, as in the chat of a
        // voice channel, and says nothing about the title bar.
        if mask.x < 0.0 || mask.y < 0.0 {
            return false;
        }
        let edge = EDGE * self.scale;
        let left = bounds.x.max(mask.x).max(place.x + edge);
        let right = (bounds.x + bounds.w)
            .min(mask.x + mask.w)
            .min(place.x + place.w - edge);
        let top = bounds.y.max(mask.y).max(place.y + edge);
        let bottom = (bounds.y + bounds.h)
            .min(mask.y + mask.h)
            .min(place.y + place.h - edge);
        left < right && top < bottom
    }
}
