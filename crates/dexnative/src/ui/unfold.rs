//! How the menu opens: the title bar button stretches downward, and what hangs
//! below the title bar swells into the panel as it goes. The button keeps its
//! width; a neck of it joins the two.

use super::layout::NECK;
use super::menu::Menu;
use super::palette::smooth;
use super::quad::{Quad, Rect};
use super::text::TextPainter;

const BUTTON_RADIUS: f32 = 7.0;
const BOX_RADIUS: f32 = 14.0;
/// Stiffness and damping of the springs. Opening runs a little past the panel
/// and settles; closing goes straight back, both ways together.
const STRETCH: (f32, f32) = (24.0, 0.72);
const SWELL: (f32, f32) = (26.0, 0.74);
const SHRINK: (f32, f32) = (30.0, 1.0);
/// Of the panel following the height of what shows, and of a tile turning
/// into the bar.
const GROW: (f32, f32) = (22.0, 0.86);
const MORPH: (f32, f32) = (24.0, 0.84);
/// Seconds the contents take to arrive, and how much faster they leave.
pub(super) const ARRIVAL: f32 = 0.48;
const LEAVING: f32 = 6.0;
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
    /// At rest at `value`.
    pub(super) fn at(value: f32) -> Self {
        Self { value, speed: 0.0 }
    }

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
        let before = self.age;
        let pace = if self.opened { 1.0 } else { -LEAVING };
        self.age = (self.age + dt * pace).clamp(0.0, ARRIVAL);
        let (target, stretch, swell) = match self.opened {
            true => (1.0, STRETCH, SWELL),
            false => (0.0, SHRINK, SHRINK),
        };
        let tall = self.tall.step(dt, target, stretch);
        let wide = self.wide.step(dt, target, swell);
        let height = self.panel_height();
        let deep = self.deep.step(dt, height, GROW);
        let chosen = f32::from(u8::from(self.section.is_some()));
        let morph = self.morph.step(dt, chosen, MORPH);
        tall || wide || deep || morph || self.age != before
    }

    /// The shape as it is now, in window pixels: the stem, as wide as the
    /// button and hanging from its place, and the body under the title bar.
    /// Closed, the stem is the button and the body has no height.
    pub fn shape(&self) -> (Rect, Rect) {
        let button = self.button_rect();
        let fit = self.fit();
        let mut full = self.panel_rect().scaled(fit);
        if self.deep.value != self.panel_height() {
            full.h = self.deep.value * fit;
        }
        let (wide, tall) = (self.wide.value.max(0.0), self.tall.value.max(0.0));
        let between = |from: f32, to: f32, t: f32| {
            if t == 1.0 {
                to
            } else {
                from + (to - from) * t
            }
        };
        let bottom = between(button.y + button.h, full.y + full.h, tall);
        let body = Rect::new(
            between(button.x, full.x, wide),
            full.y,
            between(button.w, full.w, wide),
            (bottom - full.y).max(0.0),
        );
        // Far enough into the body to cover its corners beside the neck.
        let reach = bottom.min(full.y + BOX_RADIUS + 2.0);
        let stem = Rect::new(button.x, button.y, button.w, reach - button.y);
        (stem, body)
    }

    /// How much of part `order` of the contents shows, and how far below its
    /// place it still is.
    pub(super) fn arrived(&self, order: usize) -> (f32, f32) {
        let start = FIRST + NEXT * order.min(9) as f32;
        let come = smooth(start, start + RISE, self.age);
        (come, 12.0 * (1.0 - come))
    }

    /// The button's face and what has stretched and swelled out of it, as one
    /// piece.
    pub(super) fn paint_shape(&self, out: &mut Vec<Quad>) {
        let (stem, body) = self.shape();
        let tones = self.tones;
        let face = tones.surface.mix_rgb(tones.hover, self.button_hover.value);
        if !self.showing() {
            let button = Quad::fill(stem, face).rounded(BUTTON_RADIUS);
            out.push(button.bordered(1.0, tones.edge));
            return;
        }
        let stretched = self.tall.value.clamp(0.0, 1.0);
        let swollen = self.wide.value.clamp(0.0, 1.0);
        let face = face.mix_rgb(tones.surface, smooth(0.0, 0.4, stretched));
        let line = tones.edge;
        let radius = (BUTTON_RADIUS + (BOX_RADIUS - BUTTON_RADIUS) * swollen).min(body.h / 2.0);
        // The neck flares into the body where there is room beside it.
        let flare = |room: f32| {
            if body.h > 0.0 {
                (room - radius).clamp(0.0, NECK)
            } else {
                0.0
            }
        };
        let left = flare(stem.x - body.x);
        let right = flare(body.x + body.w - (stem.x + stem.w));

        out.push(Quad::glow(body, tones.shadow.fade(swollen), 18.0).rounded(radius));
        out.push(Quad::fill(stem.inflate(1.0), line).rounded(BUTTON_RADIUS + 1.0));
        if body.h > 0.0 {
            out.push(Quad::fill(body.inflate(1.0), line).rounded(radius + 1.0));
        }
        flared(stem, body.y, (left, right), 1.0, line, out);
        out.push(Quad::fill(stem, face).rounded(BUTTON_RADIUS));
        if body.h > 0.0 {
            out.push(Quad::fill(body, face).rounded(radius));
        }
        flared(stem, body.y, (left, right), 0.0, face, out);
    }

    /// The button's label, which stays where it is.
    pub(super) fn paint_label(&self, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let button = self.button_rect();
        let left = button.x + (button.w - text.width(LABEL, 14.0)) / 2.0;
        let color = self.tones.text;
        text.draw(LABEL, (left, button.y + 18.0), 14.0, button.w, color, out);
    }
}

/// The inward curves where the sides of `stem` meet the body below it at
/// `top`, as rows one pixel high. `grown` widens them for the outline.
fn flared(
    stem: Rect,
    top: f32,
    (left, right): (f32, f32),
    grown: f32,
    color: super::quad::Hsla,
    out: &mut Vec<Quad>,
) {
    for (size, edge, outward) in [(left, stem.x, -1.0), (right, stem.x + stem.w, 1.0)] {
        for row in 0..size.ceil() as usize {
            let y = top - size + row as f32;
            let down = row as f32 + 0.5;
            let curve = (size - grown).max(0.0);
            let reach = size - (curve * curve - down * down).max(0.0).sqrt();
            // A little under the stem, so no seam shows.
            let x = if outward < 0.0 {
                edge - reach
            } else {
                edge - 0.5
            };
            let height = (size - row as f32).min(1.0);
            out.push(Quad::fill(Rect::new(x, y, reach + 0.5, height), color));
        }
    }
}
