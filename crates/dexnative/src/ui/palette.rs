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

/// The colors of the light: the full spectrum, or shades around one hue.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Palette {
    pub accent: Option<f32>,
}

impl Palette {
    /// The color at `position` on the loop, which repeats every `1.0`.
    pub fn at(&self, position: f32, alpha: f32) -> Hsla {
        let turn = position.rem_euclid(1.0);
        if let Some(hue) = self.accent {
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
