//! How the menu looks in one frame.

use super::aura::Aura;
use super::menu::{Menu, Row, BURST, HEADER, PADDING, TITLE_BAR};
use super::palette::{overshoot, smooth, Palette};
use super::quad::{Hsla, Quad, Rect};
use super::style::{PANEL, RAISED, TEXT, TEXT_DIM, TRACK, WHITE};
use super::text::TextPainter;

const RADIUS: f32 = 24.0;

impl Menu {
    fn palette(&self) -> Palette {
        Palette {
            accent: self.accents.get(self.theme).copied().flatten(),
        }
    }

    /// Append the quads that go on top of the frame, back to front: all of the
    /// menu while it shows, and only its button while it is closed and nothing
    /// of Discord's covers the title bar there.
    pub fn paint(&self, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let palette = self.palette();
        let button = self.button_rect();
        let shown = self.open.value;
        Aura {
            size: self.view,
            origin: (button.x + button.w / 2.0, button.y + button.h / 2.0),
            palette,
            age: self.age,
            flow: self.flow,
            strength: shown,
        }
        .paint(out);
        if shown > 0.0 || self.title_bar {
            self.paint_button(palette, text, out);
        }
        if shown > 0.0 {
            let (fit, scale) = (self.fit(), text.scale());
            let first = out.len();
            text.set_scale(scale * fit);
            self.paint_panel(palette, shown, text, out);
            text.set_scale(scale);
            for quad in &mut out[first..] {
                *quad = quad.scaled(fit);
            }
        }
    }

    fn paint_button(&self, palette: Palette, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let button = self.button_rect();
        let lit = self.button_hover.value.max(self.open.value);
        if lit > 0.0 {
            let halo = palette.at(self.flow * 0.2, 0.6 * lit);
            out.push(Quad::glow(button, halo, 10.0).rounded(13.0));
        }
        out.push(Quad::fill(button, RAISED).rounded(13.0));
        if lit > 0.0 {
            let from = palette.at(self.flow * 0.2, lit);
            let to = palette.at(self.flow * 0.2 + 0.3, lit);
            out.push(
                Quad::fill(button, from)
                    .gradient(90.0, from, to)
                    .rounded(13.0),
            );
        }
        let label = "Dexcord";
        let x = button.x + (button.w - text.width(label, 14.0)) / 2.0;
        text.draw(label, (x, button.y + 18.0), 14.0, button.w, TEXT, out);
    }

    fn paint_panel(
        &self,
        palette: Palette,
        shown: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let rest = self.panel_rect();
        // It grows out of the light just behind the wave, a touch past its
        // size before settling.
        let grow = overshoot((self.age - 0.14) / 0.55);
        let scale = (0.82 + 0.18 * grow) * (0.94 + 0.06 * shown);
        let alpha = smooth(0.12, 0.34, self.age) * shown;
        if alpha <= 0.0 {
            return;
        }
        let panel = Rect::new(
            rest.x + rest.w * (1.0 - scale) / 2.0,
            rest.y + rest.h * (1.0 - scale) / 2.0,
            rest.w * scale,
            rest.h * scale,
        );
        let shade = Hsla::new(0.68, 0.5, 0.02, 0.6 * alpha);
        out.push(Quad::glow(panel, shade, 28.0).rounded(RADIUS));
        // A gradient a little larger than the panel is its border.
        let edge = Rect::new(panel.x - 1.5, panel.y - 1.5, panel.w + 3.0, panel.h + 3.0);
        // Squared, or it shows through the glass while that is still faint.
        let lit = 0.95 * alpha * alpha * alpha;
        let from = palette.at(self.flow * 0.12, lit);
        let to = palette.at(self.flow * 0.12 + 0.45, lit);
        let turn = (self.flow * 50.0).rem_euclid(360.0);
        out.push(
            Quad::fill(edge, from)
                .gradient(turn, from, to)
                .rounded(RADIUS + 1.5),
        );
        out.push(Quad::fill(panel, PANEL.fade(alpha)).rounded(RADIUS));

        // A soft light that follows the pointer across the glass.
        let (x, y) = self.panel_pointer();
        if panel.contains(x, y) {
            let spot = Rect::new(x - 40.0, y - 40.0, 80.0, 80.0);
            let color = palette.at(x / self.view.0 + self.flow * 0.1, 0.2 * alpha);
            out.push(Quad::glow(spot, color, 46.0).rounded(40.0).clipped(panel));
        }

        // Contents rise into place one after another; they follow the panel's
        // resting layout, shifted with its center.
        let enter = |order: usize| {
            let start = 0.22 + 0.05 * order as f32;
            smooth(start, start + 0.3, self.age)
        };
        if let Some(plugin) = self.page {
            self.paint_page(plugin, rest, palette, alpha, text, out);
            self.paint_footer(rest, palette, alpha, text, out);
            return;
        }
        let enabled = self.rows.iter().filter(|r| r.plugin.enabled).count();
        let summary = format!("{enabled} of {} plugins enabled", self.rows.len());
        let mut header = rest;
        header.y += 14.0 * (1.0 - enter(0));
        let fade = alpha * enter(0);
        self.paint_header("Dexcord", &summary, header, palette, fade, text, out);
        if self.rows.is_empty() {
            let fade = alpha * enter(1);
            let at = (rest.x + PADDING, rest.y + HEADER + 36.0);
            let dim = TEXT_DIM.fade(fade);
            text.draw("No plugins installed", at, 15.0, rest.w, dim, out);
        }
        for (index, row) in self.rows.iter().enumerate() {
            let step = enter(index + 1);
            let mut area = Self::row_rect(rest, index);
            area.y += 18.0 * (1.0 - step);
            self.paint_row(row, area, palette, alpha * step, text, out);
        }
        let last = self.rows.len() + 1;
        self.paint_themes(rest, palette, alpha * enter(last), text, out);

        self.paint_footer(rest, palette, alpha * enter(last + 1), text, out);
    }

    fn paint_footer(
        &self,
        panel: Rect,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        if self.page.is_some() {
            self.paint_chip(self.back_rect(), "< Back", alpha, text, out);
        } else {
            let dim = TEXT_DIM.fade(alpha);
            let at = (panel.x + PADDING, panel.y + panel.h - 17.0);
            text.draw("Esc to close", at, 12.0, panel.w, dim, out);
        }

        let chip = self.sound_rect(panel);
        let (x, y) = self.panel_pointer();
        let lift = if chip.contains(x, y) { 1.0 } else { 0.55 };
        out.push(Quad::fill(chip, RAISED.fade(lift * alpha)).rounded(12.0));
        // A small light that is lit while sounds are on.
        let dot = Rect::new(chip.x + 11.0, chip.y + 9.0, 6.0, 6.0);
        let (label, color) = if self.sound {
            let color = palette.at(self.flow * 0.15, alpha);
            out.push(Quad::glow(dot, color, 5.0).rounded(3.0));
            ("Sound on", color)
        } else {
            ("Sound off", TRACK.fade(alpha))
        };
        out.push(Quad::fill(dot, color).rounded(3.0));
        let at = (chip.x + 25.0, chip.y + 16.0);
        text.draw(label, at, 12.0, chip.w - 29.0, TEXT.fade(alpha), out);
    }

    /// The mark, a title and a line under it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_header(
        &self,
        heading: &str,
        note: &str,
        panel: Rect,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let left = panel.x + PADDING;
        let y = panel.y;

        // A small orb of light as the mark.
        let orb = Rect::new(left, y + 28.0, 40.0, 40.0);
        let from = palette.at(self.flow * 0.25, alpha);
        let to = palette.at(self.flow * 0.25 + 0.4, alpha);
        out.push(Quad::glow(orb, from.fade(0.8), 12.0).rounded(20.0));
        let turn = (self.flow * 90.0).rem_euclid(360.0);
        out.push(Quad::fill(orb, from).gradient(turn, from, to).rounded(20.0));
        let core = Rect::new(orb.x + 12.0, orb.y + 12.0, 16.0, 16.0);
        out.push(Quad::glow(core, WHITE.fade(0.85 * alpha), 5.0).rounded(8.0));

        let title = left + 56.0;
        let wide = panel.w - PADDING * 2.0 - 56.0;
        let color = TEXT.fade(alpha);
        text.draw(heading, (title, y + 49.0), 26.0, wide, color, out);
        let dim = TEXT_DIM.fade(alpha);
        text.draw(note, (title, y + 69.0), 13.0, wide, dim, out);

        let line = Rect::new(left, y + HEADER - 14.0, panel.w - PADDING * 2.0, 1.0);
        let from = palette.at(self.flow * 0.12, 0.7 * alpha);
        let to = palette.at(self.flow * 0.12 + 0.45, 0.05 * alpha);
        out.push(Quad::fill(line, from).gradient(90.0, from, to));
    }

    fn paint_row(
        &self,
        row: &Row,
        area: Rect,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let hover = row.hover.value;
        out.push(Quad::fill(area, RAISED.fade(alpha * (0.35 + 0.45 * hover))).rounded(14.0));

        let left = area.x + 14.0;
        let configurable = !row.plugin.settings.is_empty();
        let wide = area.w - if configurable { 176.0 } else { 100.0 };
        let name = TEXT.fade(alpha);
        text.draw(
            &row.plugin.name,
            (left, area.y + 25.0),
            15.0,
            wide,
            name,
            out,
        );
        let dim = TEXT_DIM.fade(alpha);
        let detail = &row.plugin.description;
        text.draw(detail, (left, area.y + 44.0), 12.0, wide, dim, out);
        if configurable {
            self.paint_chip(Self::options_in(area), "Options", alpha, text, out);
        }

        let track = Rect::new(area.x + area.w - 62.0, area.y + 17.0, 46.0, 25.0);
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
        if on > 0.0 {
            out.push(Quad::glow(track, from.fade(0.55), 9.0).rounded(12.5));
        }
        out.push(Quad::fill(track, TRACK.fade(alpha)).rounded(12.5));
        out.push(
            Quad::fill(track, from)
                .gradient(90.0, from, to)
                .rounded(12.5),
        );
        let knob = Rect::new(track.x + 3.0 + 21.0 * on, track.y + 3.0, 19.0, 19.0);
        out.push(Quad::fill(knob, WHITE.fade(alpha)).rounded(9.5));
        knob
    }

    fn paint_themes(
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
        let at = (panel.x + PADDING, self.themes_top(panel) + 20.0);
        let dim = TEXT_DIM.fade(alpha);
        text.draw("THEME", at, 12.0, panel.w, dim, out);
        let (x, y) = self.panel_pointer();
        for (index, name) in self.themes.iter().enumerate() {
            let chip = self.chip_rect(panel, index);
            let selected = index == self.theme;
            let hover = chip.contains(x, y) && y >= TITLE_BAR;
            if selected {
                let from = palette.at(self.flow * 0.12, alpha);
                let to = palette.at(self.flow * 0.12 + 0.3, alpha);
                out.push(Quad::glow(chip, from.fade(0.5), 10.0).rounded(15.0));
                out.push(
                    Quad::fill(chip, from)
                        .gradient(90.0, from, to)
                        .rounded(15.0),
                );
            } else {
                let lift = if hover { 1.0 } else { 0.55 };
                out.push(Quad::fill(chip, RAISED.fade(lift * alpha)).rounded(15.0));
            }
            let wide = chip.w - 12.0;
            let left = chip.x + ((chip.w - text.width(name, 13.0)) / 2.0).max(6.0);
            let color = TEXT.fade(alpha);
            text.draw(name, (left, chip.y + 20.0), 13.0, wide, color, out);
        }
    }
}
