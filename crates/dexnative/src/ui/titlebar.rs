//! Follows the primitives of a frame to find Discord's title bar, so the
//! Dexcord button is painted as a part of it and knows when it is covered.

use super::quad::Rect;

const QUAD: u32 = 3;
const ICON: u32 = 6;
const IMAGE: u32 = 8;

/// Follows one frame, primitive by primitive, in the order they are painted.
#[derive(Debug, Clone, Copy, Default)]
pub struct TitleBar {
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
            width,
            button,
            found: false,
            covered: false,
        }
    }

    /// Whether the bar is there and nothing was painted over the button.
    pub fn shown(&self) -> bool {
        self.found && !self.covered
    }

    /// Take the next primitive: its kind and its `f32` fields by byte offset.
    /// Returns whether it is the one that reveals the bar; what belongs to the
    /// bar is to be painted right after it, below all that follows.
    pub fn observe(&mut self, kind: u32, field: impl Fn(usize) -> f32) -> bool {
        let rect = |at: usize| Rect::new(field(at), field(at + 4), field(at + 8), field(at + 12));
        match kind {
            // The window's own buttons (minimise, maximise, close) are the
            // small icons in the right end of the bar.
            ICON if !self.found => {
                let icon = rect(0x30);
                self.found = icon.x >= self.width - 150.0
                    && icon.x + icon.w <= self.width
                    && icon.y + icon.h <= 48.0
                    && (6.0..=24.0).contains(&icon.w);
                return self.found;
            }
            QUAD if self.found => {
                // Solid background alpha, or that of either gradient stop.
                let gradient = field(0x30).to_bits() != 0;
                let alpha = if gradient {
                    field(0x58).max(field(0x6c))
                } else {
                    field(0x44)
                };
                self.covered |= alpha > 0.05 && self.over_button(rect(0x10), rect(0x20));
            }
            IMAGE if self.found => self.covered |= self.over_button(rect(0x38), rect(0x48)),
            _ => {}
        }
        false
    }

    /// Whether a primitive with these bounds and content mask lies over the
    /// middle of the button.
    fn over_button(&self, bounds: Rect, mask: Rect) -> bool {
        let (x, y) = (
            self.button.x + self.button.w / 2.0,
            self.button.y + self.button.h / 2.0,
        );
        bounds.contains(x, y) && mask.contains(x, y)
    }
}
