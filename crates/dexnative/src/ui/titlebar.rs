//! Follows the primitives of a frame to find Discord's title bar, so the
//! Dexcord button shows only where that bar does and hides when covered.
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
    /// The bar's window buttons have been painted in this frame.
    found: bool,
    covered: bool,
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
        }
    }

    /// Look for a bar drawn at `scale` device pixels per logical pixel.
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Whether the bar is there and nothing was painted over the button.
    pub fn shown(&self) -> bool {
        self.found && !self.covered
    }

    /// Take the next primitive: its kind and its `f32` fields by byte offset.
    pub fn observe(&mut self, kind: u32, field: impl Fn(usize) -> f32) {
        let rect = |at: usize| Rect::new(field(at), field(at + 4), field(at + 8), field(at + 12));
        match kind {
            // The window's own buttons (minimise, maximise, close) are the
            // small icons in the right end of the bar.
            ICON if !self.found => {
                let icon = rect(0x30);
                let scale = self.scale;
                self.found = icon.x >= self.width - 150.0 * scale
                    && icon.x + icon.w <= self.width
                    && icon.y + icon.h <= 48.0 * scale
                    && (6.0 * scale..=24.0 * scale).contains(&icon.w);
            }
            QUAD if self.found => {
                // Solid background alpha, or that of either gradient stop.
                let gradient = field(0x30).to_bits() != 0;
                let alpha = if gradient {
                    field(0x58).max(field(0x6c))
                } else {
                    field(0x44)
                };
                self.covered |= alpha >= COVERING && self.over_button(rect(0x10), rect(0x20));
            }
            IMAGE if self.found => self.covered |= self.over_button(rect(0x38), rect(0x48)),
            _ => {}
        }
    }

    /// Whether a primitive with these bounds and content mask reaches over
    /// the button, which is painted above the whole frame.
    fn over_button(&self, bounds: Rect, mask: Rect) -> bool {
        // A window's own masks never start outside it. One that does belongs
        // to a layer drawn with coordinates of its own, as in the chat of a
        // voice channel, and says nothing about the title bar.
        if mask.x < 0.0 || mask.y < 0.0 {
            return false;
        }
        let button = self.button;
        let edge = EDGE * self.scale;
        let left = bounds.x.max(mask.x).max(button.x + edge);
        let right = (bounds.x + bounds.w)
            .min(mask.x + mask.w)
            .min(button.x + button.w - edge);
        let top = bounds.y.max(mask.y).max(button.y + edge);
        let bottom = (bounds.y + bounds.h)
            .min(mask.y + mask.h)
            .min(button.y + button.h - edge);
        left < right && top < bottom
    }
}
