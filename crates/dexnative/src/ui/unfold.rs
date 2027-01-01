//! How the menu opens: its button stretches down into a box, one piece with
//! it, and draws back again.

use super::menu::Menu;
use super::quad::{Quad, Rect};
use super::style::{OUTLINE, SHADOW, SURFACE};

/// Corner radius of the button and of the box under it.
pub(super) const BUTTON_RADIUS: f32 = 7.0;
const BOX_RADIUS: f32 = 10.0;

impl Menu {
    /// How far the box is out, eased: `0` closed, `1` open.
    pub(super) fn unfolded(&self) -> f32 {
        1.0 - (1.0 - self.shown.clamp(0.0, 1.0)).powi(3)
    }

    /// The box under the button as it is now, in window pixels: as wide as the
    /// button and of no height at first, the resting panel in the end.
    pub fn box_rect(&self) -> Rect {
        let full = self.panel_rect().scaled(self.fit());
        let button = self.button_rect();
        let out = self.unfolded();
        let between = |from: f32, to: f32| from + (to - from) * out;
        Rect::new(
            between(button.x, full.x),
            full.y,
            between(button.w, full.w),
            full.h * out,
        )
    }

    /// The button and the box as one shape: a shadow, a thin line around the
    /// two together, and their face.
    pub(super) fn paint_shape(&self, out: &mut Vec<Quad>) {
        let button = self.button_rect();
        let boxed = self.box_rect();
        let radius = BOX_RADIUS.min(boxed.h / 2.0);
        // The button's face reaches down into the box, which hides its lower
        // corners and fills what the box's upper ones would leave out.
        let tab = Rect::new(
            button.x,
            button.y,
            button.w,
            button.h + boxed.h.min(BOX_RADIUS),
        );
        let shadow = SHADOW.fade(self.unfolded());
        out.push(Quad::glow(boxed, shadow, 14.0).rounded(radius));
        // The lines first, so that each face covers the other's where they meet.
        out.push(Quad::fill(tab.inflate(1.0), OUTLINE).rounded(BUTTON_RADIUS + 1.0));
        out.push(Quad::fill(boxed.inflate(1.0), OUTLINE).rounded(radius + 1.0));
        out.push(Quad::fill(tab, SURFACE).rounded(BUTTON_RADIUS));
        out.push(Quad::fill(boxed, SURFACE).rounded(radius));
    }
}
