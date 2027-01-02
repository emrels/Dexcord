//! The color Discord paints at one point of the window, told from the quads
//! it draws there: the one color the Dexcord button takes from the title bar
//! behind it.

use super::quad::Hsla;

const QUAD: u32 = 3;
const SOLID: u32 = 0;
const LINEAR_GRADIENT: u32 = 1;
/// Less cover than this says too little about what is seen there.
const ENOUGH: f32 = 0.9;

/// Takes the quads of a frame in painting order and blends those at the
/// point. Everything is in device pixels.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ground {
    at: (f32, f32),
    /// Red, green and blue so far, each already times the cover.
    color: [f32; 3],
    cover: f32,
}

impl Ground {
    pub fn at(x: f32, y: f32) -> Self {
        Self {
            at: (x, y),
            ..Self::default()
        }
    }

    /// Take the next primitive: its kind and its `f32` fields by byte offset.
    /// `shown` is what a theme turns a solid color into on screen.
    pub fn observe(
        &mut self,
        kind: u32,
        field: impl Fn(usize) -> f32,
        shown: impl Fn(Hsla) -> Hsla,
    ) {
        // Only a quad keeps its content mask at 0x20.
        if kind != QUAD {
            return;
        }
        let (x, y) = self.at;
        let holds = |at: usize| {
            let (left, top) = (field(at), field(at + 4));
            x >= left && y >= top && x < left + field(at + 8) && y < top + field(at + 12)
        };
        if !holds(0x10) || !holds(0x20) {
            return;
        }
        let color = |at: usize| Hsla::new(field(at), field(at + 4), field(at + 8), field(at + 12));
        let (rgb, alpha) = match field(0x30).to_bits() {
            SOLID => {
                let solid = shown(color(0x38));
                (solid.to_rgb(), solid.a)
            }
            LINEAR_GRADIENT => {
                let size = (field(0x18), field(0x1c));
                let from = (x - field(0x10), y - field(0x14));
                let stops = (field(0x5c), field(0x70));
                let t = along(field(0x48), size, from, stops);
                let (first, second) = (color(0x4c), color(0x60));
                let mix = |a: f32, b: f32| a + (b - a) * t;
                let (a, b) = (first.to_rgb(), second.to_rgb());
                let rgb = [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])];
                (rgb, mix(first.a, second.a))
            }
            // Stripes and checks leave most of what is under them.
            _ => return,
        };
        let alpha = alpha.clamp(0.0, 1.0);
        for (kept, new) in self.color.iter_mut().zip(rgb) {
            *kept = new * alpha + *kept * (1.0 - alpha);
        }
        self.cover = alpha + self.cover * (1.0 - alpha);
    }

    /// The opaque color seen at the point, if enough was painted there.
    pub fn color(&self) -> Option<Hsla> {
        (self.cover >= ENOUGH).then(|| {
            let [r, g, b] = self.color.map(|c| c / self.cover);
            Hsla::from_rgb(r, g, b)
        })
    }
}

/// How far between the two stops of a gradient a point is, as GPUI's shader
/// has it. `size` is the quad's, `from` the point measured from its corner and
/// `angle` in CSS degrees.
fn along(angle: f32, size: (f32, f32), from: (f32, f32), stops: (f32, f32)) -> f32 {
    let radians = (angle % 360.0 - 90.0).to_radians();
    let (mut dx, mut dy) = (radians.cos(), radians.sin());
    // The shorter side is stretched to the longer one.
    if size.0 > size.1 {
        dy *= size.1 / size.0;
    } else {
        dx *= size.0 / size.1;
    }
    let (cx, cy) = (from.0 - size.0 / 2.0, from.1 - size.1 / 2.0);
    let way = (cx * dx + cy * dy) / dx.hypot(dy);
    let t = if dx.abs() > dy.abs() {
        (way + size.0 / 2.0) / size.0
    } else {
        (way + size.1 / 2.0) / size.1
    };
    ((t - stops.0) / (stops.1 - stops.0).max(f32::EPSILON)).clamp(0.0, 1.0)
}
