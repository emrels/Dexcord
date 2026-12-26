//! The light around the menu: a wave that leaves the title bar button, sets
//! the edges of the window alight, and the glow that keeps flowing there.

use super::palette::{smooth, Palette};
use super::quad::{Hsla, Quad, Rect};
use std::f32::consts::TAU;

/// Seconds the wave needs to leave the window.
const WAVE: f32 = 1.35;

/// What one frame of the light looks like.
pub struct Aura {
    /// Window size in pixels.
    pub size: (f32, f32),
    /// Where the wave starts.
    pub origin: (f32, f32),
    pub palette: Palette,
    /// Seconds since the menu opened.
    pub age: f32,
    /// Running clock of the flowing colors.
    pub flow: f32,
    /// Overall strength.
    pub strength: f32,
    /// How far the menu's closing is: the light runs back to where it came
    /// from. `0` while open, `1` once over.
    pub folding: f32,
}

impl Aura {
    pub fn paint(&self, out: &mut Vec<Quad>) {
        if self.strength <= 0.001 {
            return;
        }
        let (width, height) = self.size;
        let lifting = 1.0 - smooth(0.2, 0.9, self.folding);
        let dim = Hsla::new(0.68, 0.4, 0.03, 0.55 * self.strength * lifting);
        out.push(Quad::fill(Rect::new(0.0, 0.0, width, height), dim));
        self.wave(out);
        self.edges(out);
        self.undertow(out);
    }

    /// How far from the origin the light still is while it runs back.
    fn shore(&self) -> f32 {
        (self.reach() + 120.0) * (1.0 - smooth(0.02, 0.8, self.folding))
    }

    /// How much of the light at a point the closing has not yet taken.
    fn kept(&self, x: f32, y: f32) -> f32 {
        if self.folding <= 0.0 {
            return 1.0;
        }
        let distance = (x - self.origin.0).hypot(y - self.origin.1);
        smooth(-70.0, 70.0, self.shore() - distance) * (1.0 - smooth(0.75, 0.95, self.folding))
    }

    /// The crest drawing the light back into the button.
    fn undertow(&self, out: &mut Vec<Quad>) {
        let lit = smooth(0.0, 0.15, self.folding) * (1.0 - smooth(0.65, 0.85, self.folding));
        if lit <= 0.0 {
            return;
        }
        self.arc(self.shore(), 34.0, out, |turn| {
            let color = self
                .palette
                .at(turn - self.folding, 0.6 * lit * self.strength);
            (40.0, color, 20.0)
        });
    }

    /// Distance to the farthest corner from the origin.
    fn reach(&self) -> f32 {
        let (x, y) = self.origin;
        x.max(self.size.0 - x).hypot(y.max(self.size.1 - y))
    }

    /// How far the wave front is `age` seconds after the start.
    fn front(&self, age: f32) -> f32 {
        let t = (age / WAVE).clamp(0.0, 1.0);
        (self.reach() + 120.0) * (0.55 * t + 0.45 * (1.0 - (1.0 - t).powi(3)))
    }

    fn wave(&self, out: &mut Vec<Quad>) {
        let fade = (1.0 - smooth(0.7 * WAVE, 1.1 * WAVE, self.age))
            * (1.0 - smooth(0.0, 0.25, self.folding))
            * self.strength;
        if fade <= 0.001 {
            return;
        }
        let front = self.front(self.age);
        // The wash of color left behind the front.
        let wash = Rect::new(
            self.origin.0 - front,
            self.origin.1 - front,
            front * 2.0,
            front * 2.0,
        );
        let tint = self.palette.at(self.age * 0.5, 0.13 * fade);
        out.push(Quad::glow(wash, tint, 70.0).rounded(front));

        // One soft crest, with no hard line anywhere in the wave.
        self.arc(front, 32.0, out, |turn| {
            let color = self.palette.at(turn + self.age * 0.7, 0.58 * fade);
            (62.0, color, 28.0)
        });
    }

    /// Place a light every `spacing` pixels on the visible part of a slightly
    /// wavering circle around the origin.
    fn arc(
        &self,
        radius: f32,
        spacing: f32,
        out: &mut Vec<Quad>,
        light: impl Fn(f32) -> (f32, Hsla, f32),
    ) {
        if radius < 8.0 {
            return;
        }
        let mut angle = 0.0;
        while angle < TAU {
            let waver = (angle * 9.0 + self.age * 9.0).sin() * (radius * 0.02).min(9.0);
            let x = self.origin.0 + (radius + waver) * angle.cos();
            let y = self.origin.1 + (radius + waver) * angle.sin();
            angle += spacing / radius;
            if x < -40.0 || y < -40.0 || x > self.size.0 + 40.0 || y > self.size.1 + 40.0 {
                continue;
            }
            let (size, color, blur) = light(angle / TAU * 3.0);
            let dot = Rect::new(x - size / 2.0, y - size / 2.0, size, size);
            out.push(Quad::glow(dot, color, blur).rounded(size / 2.0));
        }
    }

    /// When the wave front gets `distance` pixels away from the origin.
    fn arrival(&self, distance: f32) -> f32 {
        // The front only moves outwards, so halving the interval finds it.
        let (mut early, mut late) = (0.0, WAVE);
        for _ in 0..16 {
            let middle = (early + late) / 2.0;
            if self.front(middle) < distance {
                early = middle;
            } else {
                late = middle;
            }
        }
        late
    }

    /// How lit the border is at a point, and how much of the flash of the
    /// wave striking it is left. It stays dark until the wave gets there.
    fn struck(&self, x: f32, y: f32) -> (f32, f32) {
        let since = self.age - self.arrival((x - self.origin.0).hypot(y - self.origin.1));
        (smooth(-0.03, 0.14, since), 1.0 - smooth(0.08, 0.75, since))
    }

    /// A point `turn` of the way clockwise around the window, and whether it
    /// lies on a horizontal edge.
    fn around(&self, turn: f32) -> (f32, f32, bool) {
        let (w, h) = self.size;
        let mut along = turn.rem_euclid(1.0) * 2.0 * (w + h);
        if along < w {
            return (along, 0.0, true);
        }
        along -= w;
        if along < h {
            return (w, along, false);
        }
        along -= h;
        if along < w {
            return (w - along, h, true);
        }
        (0.0, h - (along - w), false)
    }

    fn edges(&self, out: &mut Vec<Quad>) {
        let (width, height) = self.size;
        let count = (2.0 * (width + height) / 64.0).ceil() as usize;
        for index in 0..count {
            let turn = index as f32 / count as f32;
            let (x, y, flat) = self.around(turn);
            let (lit, flash) = self.struck(x, y);
            let lit = lit * self.strength * self.kept(x, y);
            if lit <= 0.001 {
                continue;
            }
            // Broad and bright where the wave has just hit, then calmer.
            let settle = 1.0 + 1.2 * flash;
            // Two slow waves running against each other make it breathe.
            let breath = 0.5
                + 0.3 * (turn * TAU * 3.0 + self.flow * 1.9).sin()
                + 0.2 * (turn * TAU * 7.0 - self.flow * 2.7).sin();
            let mut light = |length: f32, depth: f32, blur: f32, shift: f32, alpha: f32| {
                let (w, h) = if flat {
                    (length, depth)
                } else {
                    (depth, length)
                };
                let area = Rect::new(x - w / 2.0, y - h / 2.0, w, h);
                let position = turn * 2.0 - self.flow * 0.13 + shift;
                let strength = (alpha * (1.0 + 0.7 * flash)).min(1.0);
                let color = self.palette.at(position, strength * lit);
                out.push(Quad::glow(area, color, blur).rounded(depth.min(length) / 2.0));
            };
            light(170.0, (8.0 + 34.0 * breath) * settle, 26.0, 0.0, 0.34);
            light(130.0, (4.0 + 7.0 * breath) * settle, 8.0, 0.04, 0.45);
        }
        self.rim(out);
    }

    /// The crisp line of light on the very edge of the window.
    fn rim(&self, out: &mut Vec<Quad>) {
        const PIECES: usize = 24;
        const THICK: f32 = 2.5;
        let (width, height) = self.size;
        for (flat, far) in [(true, false), (false, true), (true, true), (false, false)] {
            let length = if flat { width } else { height } / PIECES as f32;
            for piece in 0..PIECES {
                let start = piece as f32 * length;
                let area = match (flat, far) {
                    (true, false) => Rect::new(start, 0.0, length, THICK),
                    (true, true) => Rect::new(start, height - THICK, length, THICK),
                    (false, false) => Rect::new(0.0, start, THICK, length),
                    (false, true) => Rect::new(width - THICK, start, THICK, length),
                };
                let (x, y) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
                let (lit, _) = self.struck(x, y);
                let alpha = 0.95 * lit * self.strength * self.kept(x, y);
                if alpha <= 0.001 {
                    continue;
                }
                // Continuous around the window: both ends take their color from
                // their own place on the perimeter.
                let color = |along: f32| {
                    let turn = match (flat, far) {
                        (true, false) => along,
                        (false, true) => width + along,
                        (true, true) => width + height + (width - along),
                        (false, false) => 2.0 * width + height + (height - along),
                    } / (2.0 * (width + height));
                    self.palette.at(turn * 2.0 - self.flow * 0.13, alpha)
                };
                let angle = if flat { 90.0 } else { 180.0 };
                let (from, to) = (color(start), color(start + length));
                out.push(Quad::fill(area, from).gradient(angle, from, to));
            }
        }
    }
}
