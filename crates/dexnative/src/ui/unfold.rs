//! How the menu opens: the title bar button itself grows into it. Its shape
//! springs from the button's to the panel's, and its label travels to where
//! the panel's title belongs.

use super::layout::PADDING;
use super::menu::Menu;
use super::palette::smooth;
use super::quad::{Quad, Rect};
use super::style::{CHIP, HOVER, OUTLINE, SHADOW, SURFACE, TEXT};
use super::text::TextPainter;

const BUTTON_RADIUS: f32 = 7.0;
const BOX_RADIUS: f32 = 14.0;
/// Stiffness and damping of the springs. Opening runs a little past the panel
/// and settles, the width ahead of the height; closing goes straight back.
const WIDEN: (f32, f32) = (26.0, 0.78);
const LENGTHEN: (f32, f32) = (22.0, 0.74);
const SHRINK: (f32, f32) = (30.0, 1.0);
/// Seconds the contents take to arrive, and how much faster they leave.
pub(super) const ARRIVAL: f32 = 0.48;
const LEAVING: f32 = 4.5;
/// When the first part of the contents sets off, how long after it the next
/// one does, and how long each takes.
const FIRST: f32 = 0.09;
const NEXT: f32 = 0.026;
const RISE: f32 = 0.14;
const LABEL: &str = "Dexcord";

/// A value on a spring: it keeps its speed when its target changes, so that
/// what is caught on its way turns round without a jump.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Bounce {
    pub value: f32,
    speed: f32,
}

impl Bounce {
    /// Advance by `dt` seconds towards `target`; returns whether it moved.
    fn step(&mut self, dt: f32, target: f32, (stiffness, damping): (f32, f32)) -> bool {
        if self.rests_at(target) {
            return false;
        }
        // Short steps, or a late frame would fling it past.
        let steps = (dt * 240.0).ceil().max(1.0);
        let step = dt / steps;
        for _ in 0..steps as usize {
            let pull = stiffness * stiffness * (target - self.value);
            self.speed += (pull - 2.0 * damping * stiffness * self.speed) * step;
            self.value += self.speed * step;
        }
        if (self.value - target).abs() < 0.003 && self.speed.abs() < 0.06 {
            *self = Self {
                value: target,
                speed: 0.0,
            };
        }
        true
    }

    fn rests_at(&self, target: f32) -> bool {
        self.value == target && self.speed == 0.0
    }
}

impl Menu {
    /// Whether anything of the panel shows, beyond the button.
    pub(super) fn showing(&self) -> bool {
        self.opened || !self.wide.rests_at(0.0) || !self.tall.rests_at(0.0)
    }

    /// Advance the opening or closing; returns whether it is still moving.
    pub(super) fn unfold(&mut self, dt: f32) -> bool {
        let (target, widen, lengthen, pace) = match self.opened {
            true => (1.0, WIDEN, LENGTHEN, 1.0),
            false => (0.0, SHRINK, SHRINK, -LEAVING),
        };
        let widening = self.wide.step(dt, target, widen);
        let lengthening = self.tall.step(dt, target, lengthen);
        let before = self.age;
        self.age = (self.age + dt * pace).clamp(0.0, ARRIVAL);
        widening || lengthening || self.age != before
    }

    /// The button's shape as it is now, in window pixels: the button closed,
    /// the resting panel open, and a little past it on the way.
    pub fn box_rect(&self) -> Rect {
        let full = self.panel_rect().scaled(self.fit());
        if self.wide.value == 1.0 && self.tall.value == 1.0 {
            return full;
        }
        let button = self.button_rect();
        let (wide, tall) = (self.wide.value.max(0.0), self.tall.value.max(0.0));
        let between = |from: f32, to: f32, t: f32| from + (to - from) * t;
        Rect::new(
            between(button.x, full.x, wide),
            button.y,
            between(button.w, full.w, wide),
            between(button.h, full.h, tall),
        )
    }

    /// How much of part `order` of the contents shows, and how far below its
    /// place it still is.
    pub(super) fn arrived(&self, order: usize) -> (f32, f32) {
        let start = FIRST + NEXT * order.min(9) as f32;
        let come = smooth(start, start + RISE, self.age);
        (come, 12.0 * (1.0 - come))
    }

    /// The shape: the button's face, which becomes the panel's.
    pub(super) fn paint_shape(&self, out: &mut Vec<Quad>) {
        let shape = self.box_rect();
        let out_by = self.tall.value.clamp(0.0, 1.0);
        let radius = BUTTON_RADIUS + (BOX_RADIUS - BUTTON_RADIUS) * out_by;
        let face = HOVER.mix(CHIP, self.button_hover.value);
        if self.showing() {
            out.push(Quad::glow(shape, SHADOW.fade(out_by), 18.0).rounded(radius));
            let line = OUTLINE.fade(out_by * 4.0);
            out.push(Quad::fill(shape.inflate(1.0), line).rounded(radius + 1.0));
        }
        let face = face.mix(SURFACE, smooth(0.0, 0.5, out_by));
        out.push(Quad::fill(shape, face).rounded(radius));
    }

    /// The button's label. It travels with the shape to where the title of the
    /// list belongs; a page with its own title leaves it behind.
    pub(super) fn paint_label(&self, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let button = self.button_rect();
        let rest = (
            button.x + (button.w - text.width(LABEL, 14.0)) / 2.0,
            button.y + 18.0,
        );
        let way = smooth(0.0, 1.0, self.tall.value);
        if self.page.is_some() || self.overview {
            let color = TEXT.fade(1.0 - way * 2.0);
            text.draw(LABEL, rest, 14.0, button.w, color, out);
            return;
        }
        let (panel, fit) = (self.panel_rect(), self.fit());
        let title = ((panel.x + PADDING) * fit, (panel.y + 28.0) * fit);
        let between = |from: f32, to: f32| from + (to - from) * way;
        // In half pixels, so that few sizes of each glyph are made.
        let size = (between(14.0, 16.0 * fit) * 2.0).round() / 2.0;
        let at = (between(rest.0, title.0), between(rest.1, title.1));
        text.draw(LABEL, at, size, button.w * 2.0, TEXT, out);
    }
}
