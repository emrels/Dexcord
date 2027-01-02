//! The themes, as cards of their own colors and names.

use super::layout::{GAP, HEADER, INSET};
use super::menu::Menu;
use super::palette::bump;
use super::quad::{Quad, Rect};
use super::rows::shortened;
use super::text::TextPainter;

/// Height of a card.
pub(super) const CARD: f32 = 44.0;
const SWATCH: f32 = 20.0;
/// The mark of the theme in use: a tick of Segoe MDL2 Assets.
const TICK: &str = "\u{e73e}";

impl Menu {
    /// Where the card of theme `index` is drawn.
    pub fn theme_rect(&self, index: usize) -> Rect {
        Self::card_in(self.panel_rect(), index)
    }

    /// Two cards to a line.
    pub(super) fn card_in(panel: Rect, index: usize) -> Rect {
        let width = (panel.w - INSET * 2.0 - GAP) / 2.0;
        Rect::new(
            panel.x + INSET + (width + GAP) * (index % 2) as f32,
            panel.y + HEADER + (CARD + GAP) * (index / 2) as f32,
            width,
            CARD,
        )
    }

    pub(super) fn paint_themes(&self, panel: Rect, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let (x, y) = self.panel_pointer();
        for (index, name) in self.themes.iter().enumerate() {
            let (alpha, down) = self.under_bar(index / 2);
            let mut card = Self::card_in(panel, index);
            let face = if card.contains(x, y) {
                self.tones.chip
            } else {
                self.tones.hover
            };
            card.y += down;
            let selected = index == self.theme;
            let fill = Quad::fill(card, face.fade(alpha)).rounded(10.0);
            let (width, edge) = match selected {
                true => (2.0, self.tones.text),
                false => (1.0, self.tones.edge),
            };
            out.push(fill.bordered(width, edge.fade(alpha)));

            let popped = match selected {
                true => 3.0 * bump(self.themed / 0.3),
                false => 0.0,
            };
            let top = card.y + (CARD - SWATCH) / 2.0;
            let swatch = Rect::new(card.x + 12.0, top, SWATCH, SWATCH).inflate(popped);
            let color = self.palette_of(index).at(0.0, alpha);
            let dot = Quad::fill(swatch, color).rounded(swatch.h / 2.0);
            out.push(dot.bordered(1.0, self.tones.line.fade(alpha)));

            let wide = card.w - 72.0;
            let name = shortened(name, 13.0, wide, text);
            let at = (card.x + 42.0, card.y + 27.0);
            text.draw(&name, at, 13.0, wide, self.tones.text.fade(alpha), out);
            if selected {
                let at = (card.x + card.w - 24.0, card.y + 28.0);
                text.draw(TICK, at, 12.0, 14.0, self.tones.text.fade(alpha), out);
            }
        }
    }
}
