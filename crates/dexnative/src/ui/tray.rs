//! The tray of theme swatches under the plugin list.

use super::menu::{Menu, TITLE_BAR};
use super::palette::bump;
use super::quad::{Hsla, Quad, Rect};
use super::text::TextPainter;

impl Menu {
    /// A tray with the name of the theme in use, or pointed at, and every
    /// theme as a swatch of its own colors.
    pub(super) fn paint_themes(
        &self,
        panel: Rect,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        if self.themes.is_empty() {
            return;
        }
        let tray = self.tray_rect(panel);
        out.push(Quad::fill(tray, self.tones.hover.fade(alpha)).rounded(8.0));

        let (x, y) = self.panel_pointer();
        let over = (0..self.themes.len())
            .find(|i| self.chip_rect(panel, *i).contains(x, y) && y >= TITLE_BAR);
        let left = tray.x + 10.0;
        let dim = self.tones.faint.fade(alpha);
        text.draw("Theme", (left, tray.y + 18.0), 11.0, tray.w, dim, out);
        let name = self.themes.get(over.unwrap_or(self.theme));
        let name = name.map(String::as_str).unwrap_or_default();
        let color = self.tones.text.fade(alpha);
        text.draw(name, (left, tray.y + 34.0), 13.0, 80.0, color, out);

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
            let shown = swatch.inflate(grown + popped);
            if selected {
                let ring = shown.inflate(4.0);
                out.push(
                    Quad::fill(ring, Hsla::new(0.0, 0.0, 0.0, 0.0))
                        .rounded(ring.h / 2.0)
                        .bordered(2.0, self.tones.text.fade(alpha)),
                );
            }
            let fill = Quad::fill(shown, colors.at(0.0, alpha)).rounded(shown.h / 2.0);
            out.push(fill.bordered(1.0, self.tones.line.fade(alpha)));
        }
    }
}
