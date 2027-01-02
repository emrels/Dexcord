//! The quad and shadow primitives accepted by GPUI's `Scene::insert_primitive`.
//!
//! The layout was read from Discord Phoenix 2.0.102170 and is only valid for
//! builds on the verified list.

/// Size of GPUI's primitive value, of which a quad uses the first 0xA8 bytes.
pub const PRIMITIVE_SIZE: usize = 0x100;

const SHADOW_TAG: u32 = 2;
const QUAD_TAG: u32 = 3;
const LINEAR_GRADIENT: u32 = 1;

/// Color as hue, saturation, lightness and alpha, each in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsla {
    pub h: f32,
    pub s: f32,
    pub l: f32,
    pub a: f32,
}

impl Hsla {
    pub const fn new(h: f32, s: f32, l: f32, a: f32) -> Self {
        Self { h, s, l, a }
    }

    /// The same color with its alpha multiplied by `factor`.
    pub fn fade(self, factor: f32) -> Self {
        Self {
            a: self.a * factor.clamp(0.0, 1.0),
            ..self
        }
    }

    /// Red, green and blue, each in `0.0..=1.0`.
    pub fn to_rgb(self) -> [f32; 3] {
        let chroma = (1.0 - (2.0 * self.l - 1.0).abs()) * self.s;
        let sector = self.h.rem_euclid(1.0) * 6.0;
        let second = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
        let (r, g, b) = match sector as u32 {
            0 => (chroma, second, 0.0),
            1 => (second, chroma, 0.0),
            2 => (0.0, chroma, second),
            3 => (0.0, second, chroma),
            4 => (second, 0.0, chroma),
            _ => (chroma, 0.0, second),
        };
        let base = self.l - chroma / 2.0;
        [r + base, g + base, b + base]
    }

    /// The opaque color of these red, green and blue.
    pub fn from_rgb(r: f32, g: f32, b: f32) -> Self {
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let lightness = (max + min) / 2.0;
        let chroma = max - min;
        if chroma <= f32::EPSILON {
            return Self::new(0.0, 0.0, lightness, 1.0);
        }
        let sector = if max == r {
            ((g - b) / chroma).rem_euclid(6.0)
        } else if max == g {
            (b - r) / chroma + 2.0
        } else {
            (r - g) / chroma + 4.0
        };
        let saturation = chroma / (1.0 - (2.0 * lightness - 1.0).abs());
        Self::new(sector / 6.0, saturation.min(1.0), lightness, 1.0)
    }

    /// Blend towards `other` by `t` through red, green and blue.
    pub fn mix_rgb(self, other: Self, t: f32) -> Self {
        let (from, to) = (self.to_rgb(), other.to_rgb());
        let t = t.clamp(0.0, 1.0);
        let mix = |i: usize| from[i] + (to[i] - from[i]) * t;
        Self {
            a: self.a + (other.a - self.a) * t,
            ..Self::from_rgb(mix(0), mix(1), mix(2))
        }
    }

    /// Blend towards `other` by `t`.
    pub fn mix(self, other: Self, t: f32) -> Self {
        let lerp = |a: f32, b: f32| a + (b - a) * t.clamp(0.0, 1.0);
        Self::new(
            lerp(self.h, other.h),
            lerp(self.s, other.s),
            lerp(self.l, other.l),
            lerp(self.a, other.a),
        )
    }
}

/// Rectangle in device pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    /// The area reaching `by` further on every side.
    pub fn inflate(self, by: f32) -> Self {
        Self::new(
            self.x - by,
            self.y - by,
            self.w + by * 2.0,
            self.h + by * 2.0,
        )
    }

    /// What both areas cover.
    pub fn intersect(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let right = (self.x + self.w).min(other.x + other.w);
        let bottom = (self.y + self.h).min(other.y + other.h);
        Self::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    /// The same area with every length multiplied by `factor`.
    pub fn scaled(self, factor: f32) -> Self {
        Self::new(
            self.x * factor,
            self.y * factor,
            self.w * factor,
            self.h * factor,
        )
    }
}

/// Two colors blended across a quad; `angle` is in CSS degrees, so 90 runs
/// from left to right and 180 from top to bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub angle: f32,
    pub from: Hsla,
    pub to: Hsla,
}

/// A filled, optionally rounded and bordered rectangle, or its soft glow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    pub bounds: Rect,
    pub background: Hsla,
    pub radius: f32,
    pub border_width: f32,
    pub border_color: Hsla,
    /// Replaces the solid background.
    pub gradient: Option<Gradient>,
    /// Gaussian blur radius. With one, the shape is drawn as a soft shadow of
    /// the background color that reaches three radii beyond the bounds.
    pub blur: Option<f32>,
    /// Area the shape is limited to; the whole window without one.
    pub clip: Option<Rect>,
}

impl Quad {
    pub const fn fill(bounds: Rect, background: Hsla) -> Self {
        Self {
            bounds,
            background,
            radius: 0.0,
            border_width: 0.0,
            border_color: Hsla::new(0.0, 0.0, 0.0, 0.0),
            gradient: None,
            blur: None,
            clip: None,
        }
    }

    /// A soft light in the shape of `bounds`.
    pub const fn glow(bounds: Rect, color: Hsla, blur: f32) -> Self {
        let mut quad = Self::fill(bounds, color);
        quad.blur = Some(blur);
        quad
    }

    pub const fn gradient(mut self, angle: f32, from: Hsla, to: Hsla) -> Self {
        self.gradient = Some(Gradient { angle, from, to });
        self
    }

    pub const fn clipped(mut self, area: Rect) -> Self {
        self.clip = Some(area);
        self
    }

    pub const fn rounded(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub const fn bordered(mut self, width: f32, color: Hsla) -> Self {
        self.border_width = width;
        self.border_color = color;
        self
    }

    /// Turn a quad laid out in logical pixels into one in device pixels.
    pub fn scaled(mut self, factor: f32) -> Self {
        self.bounds = self.bounds.scaled(factor);
        self.clip = self.clip.map(|clip| clip.scaled(factor));
        self.radius *= factor;
        self.border_width *= factor;
        self.blur = self.blur.map(|blur| blur * factor);
        self
    }

    /// Move the quad as if its surroundings were shrunk by `factor` around
    /// `from` and that point then put at `to`.
    pub fn transformed(self, from: (f32, f32), to: (f32, f32), factor: f32) -> Self {
        let mut quad = self.scaled(factor);
        let (dx, dy) = (to.0 - from.0 * factor, to.1 - from.1 * factor);
        quad.bounds.x += dx;
        quad.bounds.y += dy;
        if let Some(clip) = &mut quad.clip {
            clip.x += dx;
            clip.y += dy;
        }
        quad
    }

    /// Whether any of it can be seen.
    pub fn shows(&self) -> bool {
        let fill = match self.gradient {
            Some(Gradient { from, to, .. }) => from.a > 0.0 || to.a > 0.0,
            None => self.background.a > 0.0,
        };
        fill || (self.border_width > 0.0 && self.border_color.a > 0.0)
    }

    /// Encode as the primitive GPUI expects, clipped to `mask`.
    pub fn to_primitive(&self, mask: Rect) -> Primitive {
        let mut bytes = [0u8; PRIMITIVE_SIZE];
        let word = |bytes: &mut [u8; PRIMITIVE_SIZE], offset: usize, value: u32| {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        let tag = if self.blur.is_some() {
            SHADOW_TAG
        } else {
            QUAD_TAG
        };
        word(&mut bytes, 0, tag);
        if self.blur.is_none() && self.gradient.is_some() {
            word(&mut bytes, 0x30, LINEAR_GRADIENT);
        }

        let mut put = |offset: usize, values: &[f32]| {
            for (index, value) in values.iter().enumerate() {
                let start = offset + index * 4;
                bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
            }
        };
        let bounds = self.bounds;
        let mask = self.clip.unwrap_or(mask);
        let fill = self.background;
        if let Some(blur) = self.blur {
            // The area painted holds the whole falloff; the shape that is
            // blurred, and its corners, come separately.
            let spread = blur * 3.0;
            put(0x0c, &[blur]);
            put(
                0x10,
                &[
                    bounds.x - spread,
                    bounds.y - spread,
                    bounds.w + spread * 2.0,
                    bounds.h + spread * 2.0,
                ],
            );
            put(0x30, &[mask.x, mask.y, mask.w, mask.h]);
            put(0x40, &[fill.h, fill.s, fill.l, fill.a]);
            put(0x50, &[bounds.x, bounds.y, bounds.w, bounds.h]);
            put(0x60, &[self.radius; 4]);
        } else {
            put(0x10, &[bounds.x, bounds.y, bounds.w, bounds.h]);
            put(0x20, &[mask.x, mask.y, mask.w, mask.h]);
            put(0x38, &[fill.h, fill.s, fill.l, fill.a]);
            if let Some(Gradient { angle, from, to }) = self.gradient {
                put(0x48, &[angle]);
                put(0x4c, &[from.h, from.s, from.l, from.a, 0.0]);
                put(0x60, &[to.h, to.s, to.l, to.a, 1.0]);
            }
            let border = self.border_color;
            put(0x78, &[border.h, border.s, border.l, border.a]);
            put(0x88, &[self.radius; 4]);
            put(0x98, &[self.border_width; 4]);
        }

        Primitive(bytes)
    }
}

/// An encoded primitive, aligned for the pointer-sized fields GPUI reads.
#[repr(C, align(16))]
pub struct Primitive(pub [u8; PRIMITIVE_SIZE]);
