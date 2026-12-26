//! The tray of theme swatches under the plugin list.

use super::menu::{Menu, TITLE_BAR};
use super::motion::{bump, inflate};
use super::palette::Palette;
use super::quad::{Hsla, Quad, Rect};
use super::style::{RAISED, TEXT, TEXT_DIM};
use super::text::TextPainter;

impl Menu {
    /// A tray with the name of the theme in use, or pointed at, and every
    /// theme as a swatch of its own colors.
    pub(super) fn paint_themes(
        &self,
        panel: Rect,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        if self.themes.is_empty() {
            return;
        }
        let tray = self.tray_rect(panel);
        let wash = palette.tint(RAISED).fade(0.5 * alpha);
        out.push(Quad::fill(tray, wash).rounded(16.0));

        let (x, y) = self.panel_pointer();
        let over = (0..self.themes.len())
            .find(|i| self.chip_rect(panel, *i).contains(x, y) && y >= TITLE_BAR);
        let left = tray.x + 16.0;
        let dim = TEXT_DIM.fade(alpha);
        text.draw("Theme", (left, tray.y + 18.0), 11.0, tray.w, dim, out);
        let name = self.themes.get(over.unwrap_or(self.theme));
        let name = name.map(String::as_str).unwrap_or_default();
        let color = TEXT.fade(alpha);
        text.draw(name, (left, tray.y + 34.0), 13.0, 120.0, color, out);

        for index in 0..self.themes.len() {
            let swatch = self.chip_rect(panel, index);
            let selected = index == self.theme;
            let colors = self.palette_of(index);
            let grown = if over == Some(index) { 2.0 } else { 0.0 };
            let popped = if selected {
                3.0 * bump(self.themed / 0.3)
            } else {
                0.0
            };
            let shown = inflate(swatch, grown + popped);
            let from = colors.at(0.0, alpha);
            let to = colors.at(0.3, alpha);
            if selected {
                let ring = inflate(shown, 4.0);
                out.push(Quad::glow(shown, from.fade(0.6), 9.0).rounded(shown.h / 2.0));
                out.push(
                    Quad::fill(ring, Hsla::new(0.0, 0.0, 0.0, 0.0))
                        .rounded(ring.h / 2.0)
                        .bordered(2.0, TEXT.fade(alpha)),
                );
            }
            out.push(
                Quad::fill(shown, from)
                    .gradient(135.0, from, to)
                    .rounded(shown.h / 2.0),
            );
        }
    }
}
