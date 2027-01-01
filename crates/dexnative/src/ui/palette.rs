//! The iridescent colors of the menu's light, and the curves that move it.

use super::quad::Hsla;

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

/// How far a change of color has come `done` of the way through it: it runs
/// past the new color by three fifths of the way, then comes back onto it.
pub fn bounce(done: f32) -> f32 {
    const PEAK: f32 = 1.6;
    const BACK: f32 = 0.62;
    if done < BACK {
        PEAK * smooth(0.0, BACK, done)
    } else {
        PEAK - (PEAK - 1.0) * smooth(BACK, 1.0, done)
    }
}

/// The hue `t` of the way from `from` to `to`, the short way round; past `1`
/// it goes on beyond `to`.
pub fn hue_between(from: f32, to: f32, t: f32) -> f32 {
    let way = (to - from + 0.5).rem_euclid(1.0) - 0.5;
    (from + way * t).rem_euclid(1.0)
}

/// A change to a palette from another one.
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
        match self.shift {
            Some(Shift { from, done }) => {
                let leaving = settled(from, position, alpha);
                blend(leaving, color, bounce(done))
            }
            None => color,
        }
    }

    /// `surface` in the hue of these colors, where they have one.
    pub fn tint(&self, surface: Hsla) -> Hsla {
        let hue = match (self.shift, self.accent) {
            (Some(Shift { from, done }), to) => hue_between(
                from.unwrap_or(surface.h),
                to.unwrap_or(surface.h),
                bounce(done),
            ),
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
        let wave = (turn * std::f32::consts::TAU).sin();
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

/// Between two colors, going the short way round the hues; past `1` it goes on
/// beyond `to`.
fn blend(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let lerp = |a: f32, b: f32| (a + (b - a) * t).clamp(0.0, 1.0);
    Hsla::new(
        hue_between(from.h, to.h, t),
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

/// `0` outside `0..1`, rising to `1` in the middle of it.
pub fn bump(t: f32) -> f32 {
    if (0.0..1.0).contains(&t) {
        (t * std::f32::consts::PI).sin()
    } else {
        0.0
    }
}

/// Settles on `1` after running a little past it.
pub fn overshoot(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.4 * x.powi(3) + 1.4 * x.powi(2)
}
