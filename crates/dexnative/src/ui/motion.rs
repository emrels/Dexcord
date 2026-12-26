//! How the menu moves: the panel leaving its button and folding back into it,
//! and the lights that come along.

use super::menu::{Menu, CLOSE, RIPPLE, TITLE_BAR};
use super::palette::{overshoot, smooth, Palette};
use super::quad::{Hsla, Quad, Rect};
use super::style::WHITE;
use std::f32::consts::{PI, TAU};

/// Where the panel is drawn: its resting layout shrunk by `scale` and put
/// around `center`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pose {
    pub center: (f32, f32),
    pub scale: f32,
}

impl Pose {
    /// The opening `age` after the button was pressed: out of `from`, past the
    /// resting place a little, then onto it.
    fn launched(age: f32, from: (f32, f32), rest: (f32, f32)) -> Self {
        // Slow off the button, so that the eye catches it leaving.
        let time = ((age - 0.04) / 0.95).clamp(0.0, 1.0);
        let done = overshoot(time.powf(1.6));
        let left = 1.0 - done;
        // Downwards first and sideways after, so the way there is a curve.
        let fallen = 1.0 - done.max(0.0).powf(0.65);
        Self {
            center: (
                rest.0 + (from.0 - rest.0) * left,
                rest.1 + (from.1 - rest.1) * fallen,
            ),
            scale: 1.0 - 0.94 * left,
        }
    }

    /// The closing, `part` of the way done: shrink to a point, then fly `into`.
    fn folded(self, part: f32, into: (f32, f32)) -> Self {
        let fold = smooth(0.2, 0.55, part);
        let flown = ((part - 0.42) / 0.4).clamp(0.0, 1.0);
        let lerp = |from: f32, to: f32, t: f32| from + (to - from) * t;
        Self {
            center: (
                lerp(self.center.0, into.0, flown * flown),
                lerp(self.center.1, into.1, flown * (2.0 - flown)),
            ),
            scale: self.scale * (1.0 - 0.95 * fold),
        }
    }
}

impl Menu {
    /// How far the closing is: `0` while open, `1` once over.
    pub(super) fn folding(&self) -> f32 {
        if self.is_open() {
            0.0
        } else {
            (self.closing / CLOSE).clamp(0.0, 1.0)
        }
    }

    /// The button's center in the panel's terms.
    fn source(&self) -> (f32, f32) {
        let button = self.button_rect();
        let fit = self.fit();
        (
            (button.x + button.w / 2.0) / fit,
            (button.y + button.h / 2.0) / fit,
        )
    }

    /// Where the panel is now.
    pub(super) fn pose(&self) -> Pose {
        let rest = self.panel_rect();
        let rest = (rest.x + rest.w / 2.0, rest.y + rest.h / 2.0);
        let source = self.source();
        Pose::launched(self.age, source, rest).folded(self.folding(), source)
    }

    /// Lights behind the panel while it is on its way, and while it lands.
    pub(super) fn paint_wake(&self, palette: Palette, out: &mut Vec<Quad>) {
        let folding = self.folding();
        let rest = self.panel_rect();
        let rest_center = (rest.x + rest.w / 2.0, rest.y + rest.h / 2.0);
        let source = self.source();

        // The tail of the launch.
        let fading = 1.0 - smooth(0.55, 1.0, self.age);
        if folding <= 0.0 && fading > 0.0 {
            for step in (1..26).rev() {
                let age = self.age - 0.018 * step as f32;
                if age <= 0.04 {
                    continue;
                }
                let at = Pose::launched(age, source, rest_center).center;
                let thin = 1.0 - step as f32 / 26.0;
                let color = palette.at(step as f32 * 0.03 + self.flow * 0.2, 0.55 * thin * fading);
                out.push(dot(at, 24.0 + 80.0 * thin, color, 20.0));
            }
        }

        // The flash of landing.
        let landing = (self.age - 0.68) / 0.6;
        if folding <= 0.0 && (0.0..1.0).contains(&landing) {
            let grown = 4.0 + 26.0 * overshoot(landing);
            let ring = inflate(rest, grown);
            let left = 1.0 - landing;
            let color = palette.at(self.flow * 0.2 + 0.2, 0.55 * left);
            out.push(Quad::glow(inflate(rest, 6.0), color, 26.0).rounded(30.0));
            let line = palette.at(self.flow * 0.2 + 0.45, 0.7 * left * left);
            out.push(
                Quad::fill(ring, Hsla::new(0.0, 0.0, 0.0, 0.0))
                    .rounded(24.0 + grown)
                    .bordered(1.5, line),
            );
        }
    }

    /// The point of light the panel turns into on its way back.
    pub(super) fn paint_spark_home(&self, palette: Palette, out: &mut Vec<Quad>) {
        let folding = self.folding();
        let lit = smooth(0.3, 0.5, folding) * (1.0 - smooth(0.8, 0.86, folding));
        if lit <= 0.0 {
            return;
        }
        let pose = self.pose();
        for step in (1..24).rev() {
            let earlier = self.pose_at(folding - 0.009 * step as f32);
            let thin = 1.0 - step as f32 / 24.0;
            let color = palette.at(step as f32 * 0.03, 0.6 * thin * lit);
            out.push(dot(earlier.center, 6.0 + 22.0 * thin, color, 6.0));
        }
        let halo = palette.at(self.flow * 0.2, 0.9 * lit);
        out.push(dot(pose.center, 34.0, halo, 16.0));
        out.push(dot(pose.center, 14.0, WHITE.fade(lit), 4.0));
    }

    fn pose_at(&self, folding: f32) -> Pose {
        let rest = self.panel_rect();
        let rest = (rest.x + rest.w / 2.0, rest.y + rest.h / 2.0);
        let source = self.source();
        Pose::launched(self.age, source, rest).folded(folding.max(0.0), source)
    }

    /// The button as drawn: it kicks when it launches the panel and swallows
    /// it again with a bounce.
    pub(super) fn button_shape(&self) -> Rect {
        let button = self.button_rect();
        let swell = if self.is_open() {
            bump(self.age / 0.35) * 3.0
        } else {
            bump((self.folding() - 0.78) / 0.22) * 5.0
        };
        inflate(button, swell)
    }

    /// Sparks thrown off the button as the light gets back into it.
    pub(super) fn paint_sparks(&self, palette: Palette, out: &mut Vec<Quad>) {
        let burst = (self.folding() - 0.8) / 0.2;
        if self.is_open() || !(0.0..1.0).contains(&burst) {
            return;
        }
        let button = self.button_rect();
        let center = (button.x + button.w / 2.0, button.y + button.h / 2.0);
        let away = overshoot(burst);
        let left = 1.0 - burst;
        for index in 0..14 {
            let turn = index as f32 / 14.0;
            let (sin, cos) = (turn * TAU).sin_cos();
            let at = (
                center.0 + cos * (44.0 + 30.0 * away),
                center.1 + sin * (13.0 + 26.0 * away),
            );
            let color = palette.at(turn, left);
            out.push(dot(at, 2.0 + 5.0 * left, color, 2.5));
        }
    }

    /// The wave of a newly chosen theme, from its swatch across the window.
    pub(super) fn paint_ripple(&self, palette: Palette, out: &mut Vec<Quad>) {
        let part = self.themed / RIPPLE;
        if !self.is_open() || part >= 1.0 {
            return;
        }
        let swatch = self.theme_rect(self.theme).scaled(self.fit());
        let (x, y) = (swatch.x + swatch.w / 2.0, swatch.y + swatch.h / 2.0);
        let (width, height) = self.view;
        let reach = x.max(width - x).hypot((y - TITLE_BAR).max(height - y));
        let radius = 20.0 + reach * (1.0 - (1.0 - part).powi(2));
        let left = (1.0 - part) * (1.0 - part);
        let area = Rect::new(x - radius, y - radius, radius * 2.0, radius * 2.0);
        let wash = palette.at(0.15, 0.2 * left);
        out.push(Quad::glow(area, wash, 60.0).rounded(radius));
        out.push(
            Quad::fill(area, Hsla::new(0.0, 0.0, 0.0, 0.0))
                .rounded(radius)
                .bordered(3.0, palette.at(0.4, 0.75 * left)),
        );
    }
}

/// `0` outside `0..1`, rising to `1` in the middle of it.
pub(super) fn bump(t: f32) -> f32 {
    if (0.0..1.0).contains(&t) {
        (t * PI).sin()
    } else {
        0.0
    }
}

pub(super) fn inflate(area: Rect, by: f32) -> Rect {
    Rect::new(
        area.x - by,
        area.y - by,
        area.w + by * 2.0,
        area.h + by * 2.0,
    )
}

/// A round soft light `size` across.
fn dot(at: (f32, f32), size: f32, color: Hsla, blur: f32) -> Quad {
    let area = Rect::new(at.0 - size / 2.0, at.1 - size / 2.0, size, size);
    Quad::glow(area, color, blur).rounded(size / 2.0)
}
