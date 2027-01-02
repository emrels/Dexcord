//! The colors of the menu, all worked out from the one color of Discord's
//! under its button, so that nothing is lost in it whatever that color is.

use super::quad::Hsla;

/// Least contrast of small text, and of the parts of a control (WCAG 2.1).
const READABLE: f32 = 4.5;
const VISIBLE: f32 = 3.0;
/// Contrast of the main text where the ground allows it: softer than white.
const TEXT: f32 = 12.0;
/// Steps of the layers and of the line round the button and panel away from
/// the ground.
const HOVER: f32 = 1.15;
const CHIP: f32 = 1.35;
const EDGE: f32 = 1.6;

const WHITE: Hsla = Hsla::new(0.0, 0.0, 1.0, 1.0);
const BLACK: Hsla = Hsla::new(0.0, 0.0, 0.0, 1.0);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tones {
    /// The button and panel: the ground itself.
    pub surface: Hsla,
    /// The thin line that tells them from what is behind.
    pub edge: Hsla,
    /// Under a row or a tray.
    pub hover: Hsla,
    /// Small buttons.
    pub chip: Hsla,
    /// The outline of a switch that is off, and of a theme's swatch.
    pub line: Hsla,
    pub faint: Hsla,
    pub text: Hsla,
    /// Cast by the panel; lighter where the ground is light.
    pub shadow: Hsla,
}

impl Tones {
    /// The colors to draw in on `ground`.
    pub fn on(ground: Hsla) -> Self {
        let surface = Hsla { a: 1.0, ..ground };
        // White or black, whichever stands out more.
        let (ink, other) = if contrast(WHITE, surface) >= contrast(BLACK, surface) {
            (WHITE, BLACK)
        } else {
            (BLACK, WHITE)
        };
        // Layers come towards the ink, unless text on them would suffer.
        let towards = if contrast(ink, surface) >= READABLE * CHIP {
            ink
        } else {
            other
        };
        let layer = |step| reaching(surface, towards, step, surface);
        let (hover, chip) = (layer(HOVER), layer(CHIP));
        Self {
            surface,
            edge: reaching(surface, ink, EDGE, surface),
            hover,
            chip,
            line: reaching(surface, ink, VISIBLE, nearer(ink, surface, hover)),
            faint: reaching(surface, ink, READABLE, nearer(ink, surface, chip)),
            text: reaching(surface, ink, TEXT, surface),
            shadow: BLACK.fade(if ink == BLACK { 0.22 } else { 0.55 }),
        }
    }

    /// `color` as it is where it stands out on the ground; else the same hue,
    /// lighter or darker until it does.
    pub fn accent(&self, color: Hsla) -> Hsla {
        let lighter = luminance(self.text) > luminance(self.surface);
        let end = if lighter { 1.0 } else { 0.0 };
        let stands_out =
            |c: Hsla| contrast(c, self.surface) >= VISIBLE && contrast(c, self.hover) >= VISIBLE;
        if stands_out(color) {
            return color;
        }
        let at = |t: f32| Hsla {
            l: color.l + (end - color.l) * t,
            ..color
        };
        // Past the ground's own lightness first, then far enough from it.
        let t = least(|t| {
            let c = at(t);
            (luminance(c) > luminance(self.surface)) == lighter && stands_out(c)
        });
        at(t)
    }

    /// White on `color` where it shows enough for a switch's knob, else black.
    pub fn on_top(color: Hsla) -> Hsla {
        if contrast(WHITE, color) >= VISIBLE {
            WHITE
        } else {
            BLACK
        }
    }
}

/// The contrast ratio of two opaque colors, from `1` to `21`.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance(color: Hsla) -> f32 {
    let linear = |c: f32| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let [r, g, b] = color.to_rgb().map(linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Of two grounds, the one `ink` shows less on.
fn nearer(ink: Hsla, a: Hsla, b: Hsla) -> Hsla {
    if contrast(ink, a) <= contrast(ink, b) {
        a
    } else {
        b
    }
}

/// `from` moved towards `to` only as far as `ratio` against `behind` needs.
fn reaching(from: Hsla, to: Hsla, ratio: f32, behind: Hsla) -> Hsla {
    let (start, end) = (from.to_rgb(), to.to_rgb());
    let at = |t: f32| {
        let mix = |i: usize| start[i] + (end[i] - start[i]) * t;
        Hsla::from_rgb(mix(0), mix(1), mix(2))
    };
    let away = luminance(to) > luminance(behind);
    at(least(|t| {
        let c = at(t);
        (luminance(c) >= luminance(behind)) == away && contrast(c, behind) >= ratio
    }))
}

/// The least of `0..=1` from which on `enough` holds, or `1`.
fn least(enough: impl Fn(f32) -> bool) -> f32 {
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..12 {
        let middle = (low + high) / 2.0;
        if enough(middle) {
            high = middle;
        } else {
            low = middle;
        }
    }
    high
}
