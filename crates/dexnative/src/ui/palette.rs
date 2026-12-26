//! The iridescent colors of the menu's light, and the curves that move it.

use super::quad::Hsla;
use std::f32::consts::TAU;

/// Periwinkle, violet, pink, coral, amber, sky: the loop the light flows
/// through, as red, green and blue.
const IRIDESCENT: [[f32; 3]; 6] = [
    [0.45, 0.55, 1.00],
    [0.72, 0.45, 1.00],
    [1.00, 0.45, 0.82],
    [1.00, 0.38, 0.45],
    [1.00, 0.68, 0.34],
    [0.36, 0.80, 1.00],
];

/// Discord's blurple, where a change of theme starts and ends for a theme
/// without an accent of its own.
pub const BLURPLE: f32 = 0.652;

/// The hue `done` of the way through a change from `from` to `to`: once round
/// the whole wheel and on to the new one.
pub fn through(from: f32, to: f32, done: f32) -> f32 {
    let way = 1.0 + (to - from).rem_euclid(1.0);
    (from + way * smooth(0.0, 1.0, done)).rem_euclid(1.0)
}

/// A change to a palette from another one, by way of every color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shift {
    /// Accent hue changed from, if there was one.
    pub from: Option<f32>,
    /// How far along, from `0` to `1`.
    pub done: f32,
}

/// The colors of the light: the full spectrum, or shades around one hue.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Palette {
    pub accent: Option<f32>,
    /// Set while it is still changing into these colors.
    pub shift: Option<Shift>,
}

impl Palette {
    /// The color at `position` on the loop, which repeats every `1.0`.
    pub fn at(&self, position: f32, alpha: f32) -> Hsla {
        let color = settled(self.accent, position, alpha);
        let Some(Shift { from, done }) = self.shift else {
            return color;
        };
        // All the colors there are, from nearly black to nearly white.
        let hue = through(
            from.unwrap_or(BLURPLE),
            self.accent.unwrap_or(BLURPLE),
            done,
        );
        let hue = (hue + 0.1 * (position * TAU).sin()).rem_euclid(1.0);
        let spun = Hsla::new(hue, 0.95, brightness(done), alpha);
        let leaving = settled(from, position, alpha);
        blend(
            blend(leaving, spun, smooth(0.0, 0.15, done)),
            color,
            smooth(0.85, 1.0, done),
        )
    }

    /// `surface` in the hue of these colors, where they have one.
    pub fn tint(&self, surface: Hsla) -> Hsla {
        let hue = match (self.shift, self.accent) {
            (Some(Shift { from, done }), to) => {
                through(from.unwrap_or(BLURPLE), to.unwrap_or(BLURPLE), done)
            }
            (None, Some(hue)) => hue,
            (None, None) => return surface,
        };
        Hsla {
            h: hue,
            s: (surface.s + 0.08).min(1.0),
            ..surface
        }
    }
}

fn settled(accent: Option<f32>, position: f32, alpha: f32) -> Hsla {
    let turn = position.rem_euclid(1.0);
    if let Some(hue) = accent {
        let wave = (turn * TAU).sin();
        let hue = (hue + 0.09 * wave).rem_euclid(1.0);
        return Hsla::new(hue, 0.92, 0.66 + 0.08 * wave.abs(), alpha);
    }
    let scaled = turn * IRIDESCENT.len() as f32;
    let index = (scaled as usize).min(IRIDESCENT.len() - 1);
    let (from, to) = (
        IRIDESCENT[index],
        IRIDESCENT[(index + 1) % IRIDESCENT.len()],
    );
    let mix = |channel: usize| from[channel] + (to[channel] - from[channel]) * scaled.fract();
    from_rgb(mix(0), mix(1), mix(2), alpha)
}

/// How light the colors are `done` of the way through a change.
fn brightness(done: f32) -> f32 {
    const KEYS: [(f32, f32); 5] = [
        (0.0, 0.62),
        (0.18, 0.08),
        (0.5, 0.6),
        (0.8, 0.9),
        (1.0, 0.66),
    ];
    let next = KEYS
        .iter()
        .position(|(at, _)| done <= *at)
        .unwrap_or(KEYS.len() - 1)
        .max(1);
    let ((from, low), (to, high)) = (KEYS[next - 1], KEYS[next]);
    low + (high - low) * smooth(from, to, done)
}

/// Between two colors, going the short way round the hues.
fn blend(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let around = (to.h - from.h + 0.5).rem_euclid(1.0) - 0.5;
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    Hsla::new(
        (from.h + around * t).rem_euclid(1.0),
        lerp(from.s, to.s),
        lerp(from.l, to.l),
        lerp(from.a, to.a),
    )
}

fn from_rgb(r: f32, g: f32, b: f32, alpha: f32) -> Hsla {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lightness = (max + min) / 2.0;
    let chroma = max - min;
    if chroma <= f32::EPSILON {
        return Hsla::new(0.0, 0.0, lightness, alpha);
    }
    let sector = if max == r {
        ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    let saturation = chroma / (1.0 - (2.0 * lightness - 1.0).abs());
    Hsla::new(sector / 6.0, saturation.min(1.0), lightness, alpha)
}

/// `0` before `from`, `1` after `to`, smooth in between.
pub fn smooth(from: f32, to: f32, t: f32) -> f32 {
    let x = ((t - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Settles on `1` after running a little past it.
pub fn overshoot(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.4 * x.powi(3) + 1.4 * x.powi(2)
}
