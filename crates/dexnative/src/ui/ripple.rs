//! The wave that washes over the window when the menu opens: tinted discs
//! spread from the button and fade, while a wavy stroke leads them out.

use super::quad::{Hsla, Quad, Rect};
use std::f32::consts::TAU;

/// Seconds the whole effect lasts.
pub const DURATION: f32 = 1.4;
/// Seconds the front needs to reach the farthest corner.
const TRAVEL: f32 = 1.4;
/// Delay, strength and hue shift of each disc, the first leading.
const DISCS: [(f32, f32, f32); 3] = [(0.0, 0.16, 0.0), (0.09, 0.13, 0.07), (0.18, 0.11, -0.09)];
/// Ripples and the slower swell under them, as waves around the circle. They
/// are whole and fixed, so the outline closes and never jumps as it grows.
const LOBES: f32 = 34.0;
const SWELL_LOBES: f32 = 13.0;
/// Distance between the dots that make up a stroke, and their size.
const SPACING: f32 = 2.5;
const DOT: f32 = 4.5;

/// One run of the effect.
#[derive(Debug, Default)]
pub struct Ripple {
    /// Seconds since it started, or `None` while idle.
    age: Option<f32>,
}

/// Quick off the button, but still moving when the effect ends.
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    0.4 * t + 0.6 * (1.0 - (1.0 - t).powi(2))
}

/// `0` before `from`, `1` after `to`, smooth in between.
fn smooth(from: f32, to: f32, t: f32) -> f32 {
    let x = ((t - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Ripple {
    pub fn start(&mut self) {
        self.age = Some(0.0);
    }

    pub fn stop(&mut self) {
        self.age = None;
    }

    /// Advance by `dt` seconds; returns whether it is still running.
    pub fn step(&mut self, dt: f32) -> bool {
        self.age = self.age.map(|age| age + dt).filter(|age| *age < DURATION);
        self.age.is_some()
    }

    /// Append the effect spreading from `origin` over a window of `size`.
    pub fn paint(&self, origin: (f32, f32), size: (f32, f32), hue: f32, out: &mut Vec<Quad>) {
        let Some(age) = self.age else {
            return;
        };
        // The farthest corner of the window.
        let reach = origin
            .0
            .max(size.0 - origin.0)
            .hypot(origin.1.max(size.1 - origin.1));
        let radius_at = |delay: f32| reach * ease_out((age - delay) / TRAVEL);

        // The color in the middle gives way before the stroke does.
        let wash = 1.0 - smooth(0.55, 1.1, age);
        for (delay, alpha, shift) in DISCS {
            let radius = radius_at(delay);
            let alpha = alpha * wash;
            if radius <= 0.0 || alpha <= 0.002 {
                continue;
            }
            let color = Hsla::new((hue + shift).rem_euclid(1.0), 0.85, 0.62, alpha);
            let edge = color.fade(3.0 * wash);
            let disc = Rect::new(
                origin.0 - radius,
                origin.1 - radius,
                radius * 2.0,
                radius * 2.0,
            );
            out.push(Quad::fill(disc, color).rounded(radius).bordered(1.5, edge));
        }

        let gone = 1.0 - smooth(1.0, DURATION, age);
        let swell = 20.0 * smooth(0.0, 0.3, age);
        let light = Hsla::new(hue, 0.95, 0.72, 0.95 * gone);
        let soft = Hsla::new((hue + 0.08).rem_euclid(1.0), 0.9, 0.68, 0.45 * gone);
        stroke(origin, size, radius_at(0.0), swell, age * 7.0, light, out);
        stroke(
            origin,
            size,
            radius_at(0.07),
            swell * 0.7,
            -age * 5.0,
            soft,
            out,
        );
    }
}

/// A circle of `radius` whose edge waves by `swell` pixels, as dots; only the
/// part inside the window is emitted.
fn stroke(
    origin: (f32, f32),
    size: (f32, f32),
    radius: f32,
    swell: f32,
    phase: f32,
    color: Hsla,
    out: &mut Vec<Quad>,
) {
    if radius < DOT || color.a <= 0.002 {
        return;
    }
    // Waves on a tiny circle would fold over each other.
    let swell = swell.min(radius * 0.12);
    let step = SPACING / radius;
    let mut angle = 0.0;
    while angle < TAU {
        let wave =
            0.65 * (angle * LOBES + phase).sin() + 0.35 * (angle * SWELL_LOBES - phase * 0.6).sin();
        let reach = radius + swell * wave;
        let x = origin.0 + reach * angle.cos();
        let y = origin.1 + reach * angle.sin();
        if x > -DOT && y > -DOT && x < size.0 + DOT && y < size.1 + DOT {
            let dot = Rect::new(x - DOT / 2.0, y - DOT / 2.0, DOT, DOT);
            out.push(Quad::fill(dot, color).rounded(DOT / 2.0));
        }
        angle += step;
    }
}
