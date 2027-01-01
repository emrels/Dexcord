//! How a panel flies out of its button to where it rests and folds back into
//! it, and the lights that come along.

use super::aura::Aura;
use crate::ui::palette::{bump, overshoot, smooth, Palette};
use crate::ui::quad::{Hsla, Quad, Rect};
use std::f32::consts::TAU;

/// How much faster than written the opening plays: the wave, the edges and the
/// panel's arrival. Its last light settles 2.1 written seconds in, so it is over
/// 0.8 s after the press. The colors keep flowing at their own pace.
pub const PACE: f32 = 2.1 / 0.8;
/// Seconds the panel takes to fold back into its button.
pub const CLOSE: f32 = 0.62;
/// Corner radius of the resting panel.
const RADIUS: f32 = 24.0;
/// How large the panel has to be, of its resting size, for its contents to be
/// drawn. Squeezed any smaller, thousands of glyph pieces pile onto the same
/// few pixels, and sorting them holds GPUI up for tens of milliseconds a frame.
const LEGIBLE: f32 = 0.7;

/// Where the panel is drawn: its resting layout shrunk by `scale` and put
/// around `center`.
#[derive(Debug, Clone, Copy)]
pub struct Pose {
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

/// One frame of the flight.
#[derive(Debug, Clone, Copy)]
pub struct Flight {
    /// The button, in window pixels.
    pub button: Rect,
    /// Where the panel rests, in its own terms: window pixels divided by `fit`.
    /// The panel, its wake and the light going home are painted in these; the
    /// host scales them by `fit` afterwards.
    pub panel: Rect,
    /// How much the panel is shrunk to fit a low window.
    pub fit: f32,
    /// Whether it is open, or opening.
    pub open: bool,
    /// Written seconds since the opening press, which run [`PACE`] fast.
    pub age: f32,
    /// How far the closing is: `0` while open, `1` once over.
    pub folding: f32,
    /// Running clock of the flowing colors.
    pub flow: f32,
    pub palette: Palette,
}

impl Flight {
    /// The button's center in the panel's terms.
    fn source(&self) -> (f32, f32) {
        (
            (self.button.x + self.button.w / 2.0) / self.fit,
            (self.button.y + self.button.h / 2.0) / self.fit,
        )
    }

    fn rest(&self) -> (f32, f32) {
        let rest = self.panel;
        (rest.x + rest.w / 2.0, rest.y + rest.h / 2.0)
    }

    /// Where the panel is now.
    pub fn pose(&self) -> Pose {
        self.pose_at(self.folding)
    }

    fn pose_at(&self, folding: f32) -> Pose {
        let source = self.source();
        Pose::launched(self.age, source, self.rest()).folded(folding.max(0.0), source)
    }

    /// The wave and the window's edges, in a window of `view` pixels.
    pub fn aura(&self, view: (f32, f32)) -> Aura {
        let button = self.button;
        Aura {
            size: view,
            origin: (button.x + button.w / 2.0, button.y + button.h / 2.0),
            palette: self.palette,
            age: self.age,
            flow: self.flow,
            strength: smooth(0.0, 0.2, self.age),
            folding: self.folding,
        }
    }

    /// How much of the panel shows.
    pub fn alpha(&self) -> f32 {
        smooth(0.04, 0.3, self.age) * (1.0 - smooth(0.46, 0.6, self.folding))
    }

    /// The panel itself in `surface`: its shadow, its face and a thin line of
    /// the palette's color, which thickens as the panel folds and its corners
    /// round off into a drop of light.
    pub fn paint_glass(&self, surface: Hsla, out: &mut Vec<Quad>) {
        let rest = self.panel;
        let alpha = self.alpha();
        let fold = smooth(0.2, 0.5, self.folding);
        let radius = RADIUS + (rest.w.min(rest.h) / 2.0 - RADIUS) * fold;

        let shade = Hsla::new(0.68, 0.5, 0.02, 0.6 * alpha);
        out.push(Quad::glow(rest, shade, 28.0).rounded(radius));
        let lit = self.palette.at(0.0, 0.7 * alpha);
        out.push(
            Quad::fill(rest, surface.fade(alpha))
                .rounded(radius)
                .bordered(1.0 + 6.0 * fold, lit),
        );
    }

    /// Whether the panel is large enough for its contents to be drawn.
    pub fn legible(&self) -> bool {
        self.pose().scale >= LEGIBLE
    }

    /// Take what was painted where the panel rests to where it is.
    pub fn carry(&self, quads: &mut [Quad]) {
        let (from, pose) = (self.rest(), self.pose());
        for quad in quads {
            *quad = quad.transformed(from, pose.center, pose.scale);
        }
    }

    /// Contents rise into place one after another, and leave the other way
    /// round: how much of part `order` of `last` shows, and how far below its
    /// place it sits.
    pub fn entering(&self, order: usize, last: usize) -> (f32, f32) {
        let start = 0.45 + 0.055 * order as f32;
        let come = smooth(start, start + 0.35, self.age);
        let start = 0.025 * last.saturating_sub(order) as f32;
        let go = smooth(start, start + 0.16, self.folding);
        (come * (1.0 - go), 20.0 * (1.0 - come) - 14.0 * go)
    }

    /// Lights behind the panel while it is on its way.
    pub fn paint_wake(&self, out: &mut Vec<Quad>) {
        let (rest, source) = (self.rest(), self.source());

        // The tail of the launch.
        let fading = 1.0 - smooth(0.55, 1.0, self.age);
        if self.folding <= 0.0 && fading > 0.0 {
            for step in (1..26).rev() {
                let age = self.age - 0.018 * step as f32;
                if age <= 0.04 {
                    continue;
                }
                let at = Pose::launched(age, source, rest).center;
                let thin = 1.0 - step as f32 / 26.0;
                let hue = step as f32 * 0.03 + self.flow * 0.2;
                let color = self.palette.at(hue, 0.55 * thin * fading);
                out.push(dot(at, 24.0 + 80.0 * thin, color, 20.0));
            }
        }
    }

    /// The point of light the panel turns into on its way back.
    pub fn paint_spark_home(&self, out: &mut Vec<Quad>) {
        let folding = self.folding;
        let lit = smooth(0.3, 0.5, folding) * (1.0 - smooth(0.8, 0.86, folding));
        if lit <= 0.0 {
            return;
        }
        let pose = self.pose();
        for step in (1..24).rev() {
            let earlier = self.pose_at(folding - 0.009 * step as f32);
            let thin = 1.0 - step as f32 / 24.0;
            let color = self.palette.at(step as f32 * 0.03, 0.6 * thin * lit);
            out.push(dot(earlier.center, 6.0 + 22.0 * thin, color, 6.0));
        }
        let halo = self.palette.at(self.flow * 0.2, 0.9 * lit);
        out.push(dot(pose.center, 34.0, halo, 16.0));
        out.push(dot(pose.center, 14.0, WHITE.fade(lit), 4.0));
    }

    /// The button as drawn: it kicks when it launches the panel and swallows
    /// it again with a bounce.
    pub fn button_shape(&self) -> Rect {
        let swell = if self.open {
            bump(self.age / 0.35) * 3.0
        } else {
            bump((self.folding - 0.78) / 0.22) * 5.0
        };
        self.button.inflate(swell)
    }

    /// The button's face in `surface`, lit while open, until it has swallowed
    /// the closing light, and as far as the pointer is on it (`hover`).
    pub fn paint_button(&self, surface: Hsla, hover: f32, out: &mut Vec<Quad>) {
        let button = self.button_shape();
        let radius = button.h / 2.0;
        let open = if self.open {
            1.0
        } else {
            1.0 - smooth(0.88, 1.0, self.folding)
        };
        let lit = hover.max(open);
        if lit > 0.0 {
            let halo = self.palette.at(self.flow * 0.2, 0.6 * lit);
            out.push(Quad::glow(button, halo, 10.0).rounded(radius));
        }
        out.push(Quad::fill(button, surface).rounded(radius));
        if lit > 0.0 {
            let from = self.palette.at(self.flow * 0.2, lit);
            let to = self.palette.at(self.flow * 0.2 + 0.3, lit);
            out.push(
                Quad::fill(button, from)
                    .gradient(90.0, from, to)
                    .rounded(radius),
            );
        }
    }

    /// Sparks thrown off the button as the light gets back into it.
    pub fn paint_sparks(&self, out: &mut Vec<Quad>) {
        let burst = (self.folding - 0.8) / 0.2;
        if self.open || !(0.0..1.0).contains(&burst) {
            return;
        }
        let button = self.button;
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
            let color = self.palette.at(turn, left);
            out.push(dot(at, 2.0 + 5.0 * left, color, 2.5));
        }
    }
}

const WHITE: Hsla = Hsla::new(0.0, 0.0, 1.0, 1.0);

/// A round soft light `size` across.
fn dot(at: (f32, f32), size: f32, color: Hsla, blur: f32) -> Quad {
    let area = Rect::new(at.0 - size / 2.0, at.1 - size / 2.0, size, size);
    Quad::glow(area, color, blur).rounded(size / 2.0)
}
