//! The light around the menu: a wave that leaves the title bar button, sets
//! the edges of the window alight, and the glow that keeps flowing there.

use super::palette::{smooth, Palette};
use super::quad::{Hsla, Quad, Rect};
use std::f32::consts::TAU;

/// Seconds the wave needs to leave the window.
const WAVE: f32 = 1.15;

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
    /// Overall strength, fading to `0` as the menu closes.
    pub strength: f32,
}

impl Aura {
    pub fn paint(&self, out: &mut Vec<Quad>) {
        if self.strength <= 0.001 {
            return;
        }
        let (width, height) = self.size;
        let dim = Hsla::new(0.68, 0.4, 0.03, 0.55 * self.strength);
        out.push(Quad::fill(Rect::new(0.0, 0.0, width, height), dim));
        self.wave(out);
        self.edges(out);
    }

    /// Distance to the farthest corner from the origin.
    fn reach(&self) -> f32 {
        let (x, y) = self.origin;
        x.max(self.size.0 - x).hypot(y.max(self.size.1 - y))
    }

    /// How far the wave front is `age` seconds after the start.
    fn front(&self, age: f32) -> f32 {
        let t = (age / WAVE).clamp(0.0, 1.0);
        (self.reach() + 120.0) * (0.35 * t + 0.65 * (1.0 - (1.0 - t).powi(3)))
    }

    fn wave(&self, out: &mut Vec<Quad>) {
        let fade = (1.0 - smooth(0.55, WAVE, self.age)) * self.strength;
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

        // Two soft crests, then a thin bright edge like light through a lens.
        self.arc(front, 34.0, out, |turn| {
            let color = self.palette.at(turn + self.age * 0.7, 0.55 * fade);
            (56.0, color, Some(24.0))
        });
        self.arc(self.front(self.age - 0.1), 40.0, out, |turn| {
            let color = self.palette.at(turn + 0.4 - self.age * 0.5, 0.3 * fade);
            (44.0, color, Some(30.0))
        });
        // Split like light through a lens: a bright edge and a colored echo.
        self.arc(front, 2.6, out, |turn| {
            let mut color = self.palette.at(turn + self.age * 0.7, 0.85 * fade);
            color.l = 0.9;
            (3.0, color, None)
        });
        self.arc(front - 12.0, 2.6, out, |turn| {
            let color = self.palette.at(turn + self.age * 0.7 + 0.5, 0.4 * fade);
            (2.5, color, None)
        });
    }

    /// Place a mark every `spacing` pixels on the visible part of a slightly
    /// wavering circle around the origin.
    fn arc(
        &self,
        radius: f32,
        spacing: f32,
        out: &mut Vec<Quad>,
        mark: impl Fn(f32) -> (f32, Hsla, Option<f32>),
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
            let (size, color, blur) = mark(angle / TAU * 3.0);
            let dot = Rect::new(x - size / 2.0, y - size / 2.0, size, size);
            out.push(match blur {
                Some(blur) => Quad::glow(dot, color, blur).rounded(size / 2.0),
                None => Quad::fill(dot, color).rounded(size / 2.0),
            });
        }
    }

    /// How lit the border is at a point: it catches as the wave passes.
    fn ignition(&self, x: f32, y: f32) -> f32 {
        let distance = (x - self.origin.0).hypot(y - self.origin.1) / self.reach();
        smooth(0.0, 0.35, self.age - distance * 0.55)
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
        // Broad at first, then calmer.
        let settle = 1.0 + 0.9 * (1.0 - smooth(0.5, 2.0, self.age));
        let count = (2.0 * (width + height) / 64.0).ceil() as usize;
        for index in 0..count {
            let turn = index as f32 / count as f32;
            let (x, y, flat) = self.around(turn);
            let lit = self.ignition(x, y) * self.strength;
            if lit <= 0.001 {
                continue;
            }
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
                let color = self.palette.at(position, alpha * lit);
                out.push(Quad::glow(area, color, blur).rounded(depth.min(length) / 2.0));
            };
            light(170.0, (8.0 + 34.0 * breath) * settle, 26.0, 0.0, 0.34);
            light(130.0, (4.0 + 7.0 * breath) * settle, 8.0, 0.04, 0.45);
        }
        self.rim(out);
    }

    /// The crisp line of light on the very edge of the window.
    fn rim(&self, out: &mut Vec<Quad>) {
        const PIECES: usize = 8;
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
                let lit = self.ignition(area.x + area.w / 2.0, area.y + area.h / 2.0);
                let alpha = 0.95 * lit * self.strength;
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
