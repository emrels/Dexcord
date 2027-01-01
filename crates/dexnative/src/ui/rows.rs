//! A plugin's row in the list, and the switch it shares with settings pages.

use super::menu::{Menu, Row};
use super::palette::Palette;
use super::quad::{Quad, Rect};
use super::style::{CHIP, FAINT, HOVER, OFF, TEXT, WHITE};
use super::text::TextPainter;

impl Menu {
    pub(super) fn paint_row(
        &self,
        row: &Row,
        area: Rect,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        // Bare until the pointer is on it.
        let hover = row.hover.value;
        if hover > 0.0 {
            out.push(Quad::fill(area, HOVER.fade(alpha * hover)).rounded(8.0));
        }

        let left = area.x + 10.0;
        let configurable = row.plugin.has_page();
        let wide = area.w - if configurable { 110.0 } else { 72.0 };
        let name = TEXT.fade(alpha);
        text.draw(
            &row.plugin.name,
            (left, area.y + 22.0),
            14.0,
            wide,
            name,
            out,
        );
        let dim = FAINT.fade(alpha);
        let detail = &row.plugin.description;
        text.draw(detail, (left, area.y + 40.0), 12.0, wide, dim, out);
        if configurable {
            self.paint_more(Self::options_in(area), alpha, out);
        }

        let track = Rect::new(area.x + area.w - 52.0, area.y + 15.0, 42.0, 22.0);
        self.paint_switch(track, row.knob.value, palette, alpha, out);
    }

    /// Three dots that open a plugin's settings.
    fn paint_more(&self, area: Rect, alpha: f32, out: &mut Vec<Quad>) {
        let (x, y) = self.panel_pointer();
        let over = area.contains(x, y);
        if over {
            out.push(Quad::fill(area, CHIP.fade(alpha)).rounded(8.0));
        }
        let color = if over { TEXT } else { FAINT }.fade(alpha);
        let (x, y) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        for step in [-7.0, 0.0, 7.0] {
            let at = Rect::new(x + step - 2.0, y - 2.0, 4.0, 4.0);
            out.push(Quad::fill(at, color).rounded(2.0));
        }
    }

    /// A switch `on` of the way across `track`.
    pub(super) fn paint_switch(
        &self,
        track: Rect,
        on: f32,
        palette: Palette,
        alpha: f32,
        out: &mut Vec<Quad>,
    ) {
        let round = track.h / 2.0;
        out.push(Quad::fill(track, OFF.fade(alpha)).rounded(round));
        out.push(Quad::fill(track, palette.at(0.0, alpha * on)).rounded(round));
        // The knob stretches while it travels.
        let size = track.h - 6.0;
        let wide = size + 8.0 * (4.0 * on * (1.0 - on)).clamp(0.0, 1.0);
        let x = track.x + 3.0 + (track.w - 6.0 - wide) * on;
        let knob = Rect::new(x, track.y + 3.0, wide, size);
        out.push(Quad::fill(knob, WHITE.fade(alpha)).rounded(size / 2.0));
    }
}
