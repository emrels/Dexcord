//! Colors the menu's surfaces and text are drawn in.

use super::quad::Hsla;

pub(super) const PANEL: Hsla = Hsla::new(0.68, 0.28, 0.075, 0.95);
pub(super) const RAISED: Hsla = Hsla::new(0.68, 0.22, 0.16, 1.0);
pub(super) const TRACK: Hsla = Hsla::new(0.68, 0.12, 0.28, 1.0);
pub(super) const TEXT: Hsla = Hsla::new(0.0, 0.0, 0.97, 1.0);
pub(super) const TEXT_DIM: Hsla = Hsla::new(0.68, 0.14, 0.68, 1.0);
pub(super) const WHITE: Hsla = Hsla::new(0.0, 0.0, 1.0, 1.0);

// The drop-down menu and its button: plain dark greys, without a hue.
pub(super) const SURFACE: Hsla = Hsla::new(0.0, 0.0, 0.10, 1.0);
pub(super) const OUTLINE: Hsla = Hsla::new(0.0, 0.0, 0.22, 1.0);
pub(super) const HOVER: Hsla = Hsla::new(0.0, 0.0, 0.16, 1.0);
pub(super) const CHIP: Hsla = Hsla::new(0.0, 0.0, 0.23, 1.0);
pub(super) const OFF: Hsla = Hsla::new(0.0, 0.0, 0.32, 1.0);
pub(super) const FAINT: Hsla = Hsla::new(0.0, 0.0, 0.65, 1.0);
pub(super) const SHADOW: Hsla = Hsla::new(0.0, 0.0, 0.0, 0.55);
