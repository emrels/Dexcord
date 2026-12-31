//! The label that says which plugin what the pointer is on belongs to, for
//! what does not say so itself: an item in one of Discord's rows and a panel
//! too small for a strip with its plugin's name.

use super::quad::{Hsla, Quad, Rect};
use super::style::{PANEL, TEXT, TRACK};
use super::text::TextPainter;

const HEIGHT: f32 = 20.0;
const SIZE: f32 = 11.0;
/// Room left and right of the label.
const PADDING: f32 = 6.0;
/// Between the label and what it is about.
const AWAY: f32 = 4.0;

/// Name `plugin` beside `of`, in a window of `view` pixels: under what is in
/// the upper half of it and over what is in the lower.
pub fn paint(
    plugin: &str,
    of: Rect,
    view: (f32, f32),
    text: &mut TextPainter,
    out: &mut Vec<Quad>,
) {
    let label = format!("Plugin: {plugin}");
    let width = (text.width(&label, SIZE).ceil() + 2.0 * PADDING).min(view.0);
    let x = (of.x + (of.w - width) / 2.0).min(view.0 - width).max(0.0);
    let y = if of.y + of.h / 2.0 < view.1 / 2.0 {
        of.y + of.h + AWAY
    } else {
        of.y - AWAY - HEIGHT
    };
    let area = Rect::new(x, y, width, HEIGHT);
    // Opaque: nothing under it may be read as part of the name.
    let solid = Hsla { a: 1.0, ..PANEL };
    let tag = Quad::fill(area, solid).rounded(4.0);
    out.push(tag.bordered(1.0, TRACK.fade(0.8)));
    let baseline = y + (HEIGHT + SIZE * 0.7) / 2.0;
    text.draw(&label, (x + PADDING, baseline), SIZE, width, TEXT, out);
}
