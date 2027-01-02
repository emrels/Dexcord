//! Colors the menu's surfaces and text are drawn in.

use super::quad::Hsla;

pub(super) const PANEL: Hsla = Hsla::new(0.68, 0.28, 0.075, 0.95);
pub(super) const RAISED: Hsla = Hsla::new(0.68, 0.22, 0.16, 1.0);
pub(super) const TRACK: Hsla = Hsla::new(0.68, 0.12, 0.28, 1.0);
pub(super) const TEXT: Hsla = Hsla::new(0.0, 0.0, 0.97, 1.0);
pub(super) const TEXT_DIM: Hsla = Hsla::new(0.68, 0.14, 0.68, 1.0);
pub(super) const WHITE: Hsla = Hsla::new(0.0, 0.0, 1.0, 1.0);

// The drop-down menu takes its colors from Discord, see `tones`; this is what
// it starts from until Discord's own is read.
pub(super) const SURFACE: Hsla = Hsla::new(0.0, 0.0, 0.10, 1.0);
