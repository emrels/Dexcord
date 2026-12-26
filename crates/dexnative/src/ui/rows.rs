//! A plugin's row in the list, and the switch it shares with settings pages.

use super::menu::{Menu, Row, BURST};
use super::motion::inflate;
use super::palette::{overshoot, Palette};
use super::quad::{Quad, Rect};
use super::style::{RAISED, TEXT, TEXT_DIM, TRACK, WHITE};
use super::text::TextPainter;

impl Menu {
    pub(super) fn paint_row(
        &self,
        (index, row): (usize, &Row),
        area: Rect,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        // Bare until the pointer is on it.
        let hover = row.hover.value;
        if hover > 0.0 {
            let wash = palette.tint(RAISED).fade(alpha * 0.75 * hover);
            out.push(Quad::fill(area, wash).rounded(14.0));
        }

        let badge = Rect::new(area.x + 12.0, area.y + (area.h - 34.0) / 2.0, 34.0, 34.0);
        let badge = inflate(badge, 1.5 * hover);
        self.paint_badge(index, row, badge, palette, alpha, text, out);

        let left = area.x + 60.0;
        let configurable = !row.plugin.settings.is_empty();
        let wide = area.w - if configurable { 176.0 } else { 134.0 };
        let name = TEXT.fade(alpha);
        text.draw(
            &row.plugin.name,
            (left, area.y + 22.0),
            15.0,
            wide,
            name,
            out,
        );
        let dim = TEXT_DIM.fade(alpha);
        let detail = &row.plugin.description;
        text.draw(detail, (left, area.y + 40.0), 12.0, wide, dim, out);
        if configurable {
            self.paint_more(Self::options_in(area), alpha, out);
        }

        let track = Rect::new(area.x + area.w - 56.0, area.y + 15.0, 42.0, 22.0);
        let knob = self.paint_switch(track, row.knob.value, palette, alpha, out);

        // A flash of light from a switch that was just flipped.
        let spent = row.switched / BURST;
        if spent < 1.0 {
            let size = 24.0 + 60.0 * overshoot(spent);
            let flash = Rect::new(
                knob.x + knob.w / 2.0 - size / 2.0,
                knob.y + knob.h / 2.0 - size / 2.0,
                size,
                size,
            );
            let color = palette.at(self.flow * 0.15 + 0.15, 0.55 * (1.0 - spent) * alpha);
            out.push(Quad::glow(flash, color, 14.0).rounded(size / 2.0));
        }
    }

    /// A plugin's initial on a tile, lit while the plugin is enabled.
    #[allow(clippy::too_many_arguments)]
    fn paint_badge(
        &self,
        index: usize,
        row: &Row,
        badge: Rect,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let on = row.knob.value;
        let radius = badge.h / 3.0;
        out.push(Quad::fill(badge, palette.tint(TRACK).fade(0.55 * alpha)).rounded(radius));
        if on > 0.0 {
            // Each a little further round the colors than the one above.
            let position = self.flow * 0.1 + 0.13 * index as f32;
            let from = palette.at(position, 0.9 * alpha * on);
            let to = palette.at(position + 0.22, 0.9 * alpha * on);
            out.push(Quad::glow(badge, from.fade(0.35), 8.0).rounded(radius));
            out.push(
                Quad::fill(badge, from)
                    .gradient(135.0, from, to)
                    .rounded(radius),
            );
        }
        let initial = row.plugin.name.chars().next();
        let initial: String = initial.into_iter().flat_map(char::to_uppercase).collect();
        let x = badge.x + (badge.w - text.width(&initial, 16.0)) / 2.0;
        let color = TEXT_DIM.mix(WHITE, on).fade(alpha);
        let baseline = badge.y + badge.h / 2.0 + 6.0;
        text.draw(&initial, (x, baseline), 16.0, badge.w, color, out);
    }

    /// Three dots that open a plugin's settings.
    fn paint_more(&self, area: Rect, alpha: f32, out: &mut Vec<Quad>) {
        let (x, y) = self.panel_pointer();
        let over = area.contains(x, y);
        if over {
            out.push(Quad::fill(area, TRACK.fade(0.6 * alpha)).rounded(13.0));
        }
        let color = if over { TEXT } else { TEXT_DIM }.fade(alpha);
        let (x, y) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        for step in [-7.0, 0.0, 7.0] {
            let at = Rect::new(x + step - 2.0, y - 2.0, 4.0, 4.0);
            out.push(Quad::fill(at, color).rounded(2.0));
        }
    }

    /// A switch `on` of the way across `track`; returns where its knob is.
    pub(super) fn paint_switch(
        &self,
        track: Rect,
        on: f32,
        palette: Palette,
        alpha: f32,
        out: &mut Vec<Quad>,
    ) -> Rect {
        let from = palette.at(self.flow * 0.15, alpha * on);
        let to = palette.at(self.flow * 0.15 + 0.3, alpha * on);
        let round = track.h / 2.0;
        if on > 0.0 {
            out.push(Quad::glow(track, from.fade(0.55), 9.0).rounded(round));
        }
        out.push(Quad::fill(track, TRACK.fade(alpha)).rounded(round));
        out.push(
            Quad::fill(track, from)
                .gradient(90.0, from, to)
                .rounded(round),
        );
        // The knob stretches while it travels.
        let size = track.h - 6.0;
        let wide = size + 8.0 * (4.0 * on * (1.0 - on)).clamp(0.0, 1.0);
        let x = track.x + 3.0 + (track.w - 6.0 - wide) * on;
        let knob = Rect::new(x, track.y + 3.0, wide, size);
        out.push(Quad::fill(knob, WHITE.fade(alpha)).rounded(size / 2.0));
        knob
    }
}
