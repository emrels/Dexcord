//! The quad primitive accepted by GPUI's `Scene::insert_primitive`.
//!
//! The layout was read from Discord Phoenix 2.0.102170 and is only valid for
//! builds on the verified list.

/// Size of GPUI's primitive value, of which a quad uses the first 0xA8 bytes.
pub const PRIMITIVE_SIZE: usize = 0x100;

const QUAD_TAG: u32 = 3;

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
#[derive(Debug, Clone, Copy, PartialEq)]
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
}

/// A filled, optionally rounded and bordered rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    pub bounds: Rect,
    pub background: Hsla,
    pub radius: f32,
    pub border_width: f32,
    pub border_color: Hsla,
}

impl Quad {
    pub const fn fill(bounds: Rect, background: Hsla) -> Self {
        Self {
            bounds,
            background,
            radius: 0.0,
            border_width: 0.0,
            border_color: Hsla::new(0.0, 0.0, 0.0, 0.0),
        }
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

    /// Encode as the primitive GPUI expects, clipped to `mask`.
    pub fn to_primitive(&self, mask: Rect) -> Primitive {
        let mut bytes = [0u8; PRIMITIVE_SIZE];
        bytes[..4].copy_from_slice(&QUAD_TAG.to_le_bytes());

        let mut put = |offset: usize, values: &[f32]| {
            for (index, value) in values.iter().enumerate() {
                let start = offset + index * 4;
                bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
            }
        };
        let bounds = self.bounds;
        put(0x10, &[bounds.x, bounds.y, bounds.w, bounds.h]);
        put(0x20, &[mask.x, mask.y, mask.w, mask.h]);
        let fill = self.background;
        put(0x38, &[fill.h, fill.s, fill.l, fill.a]);
        let border = self.border_color;
        put(0x78, &[border.h, border.s, border.l, border.a]);
        put(0x88, &[self.radius; 4]);
        put(0x98, &[self.border_width; 4]);

        Primitive(bytes)
    }
}

/// An encoded primitive, aligned for the pointer-sized fields GPUI reads.
#[repr(C, align(16))]
pub struct Primitive(pub [u8; PRIMITIVE_SIZE]);
