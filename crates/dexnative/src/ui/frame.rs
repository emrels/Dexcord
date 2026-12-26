//! Tells the main window's frames apart by how far right their quads reach.

const QUAD: u32 = 3;
/// Where a quad keeps its content mask; other primitives keep other data there.
const MASK_X: usize = 0x20;
const MASK_WIDTH: usize = 0x28;
/// Wider than any window. Discord draws some quads unclipped, with an enormous
/// mask that says nothing about the window's size.
const UNCLIPPED: f32 = 100_000.0;

/// The right edge of what one frame paints.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameExtent {
    right: f32,
}

impl FrameExtent {
    /// Take the next primitive: its kind and its `f32` fields by byte offset.
    pub fn observe(&mut self, kind: u32, field: impl Fn(usize) -> f32) {
        if kind == QUAD {
            let right = field(MASK_X) + field(MASK_WIDTH);
            if right < UNCLIPPED {
                self.right = self.right.max(right);
            }
        }
    }

    /// Whether the frame spans a window `width` pixels wide.
    pub fn fills(&self, width: f32) -> bool {
        (self.right - width).abs() <= 2.0
    }
}
