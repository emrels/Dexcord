//! How the menu looks in one frame.

use super::aura::Aura;
use super::menu::{Menu, Row, BURST, HEADER, PADDING, TITLE_BAR};
use super::palette::{overshoot, smooth, Palette};
use super::quad::{Hsla, Quad, Rect};
use super::text::TextPainter;
use std::f32::consts::TAU;

const PANEL: Hsla = Hsla::new(0.68, 0.28, 0.075, 0.95);
const RAISED: Hsla = Hsla::new(0.68, 0.22, 0.16, 1.0);
const TRACK: Hsla = Hsla::new(0.68, 0.12, 0.28, 1.0);
const TEXT: Hsla = Hsla::new(0.0, 0.0, 0.97, 1.0);
const TEXT_DIM: Hsla = Hsla::new(0.68, 0.14, 0.68, 1.0);
const WHITE: Hsla = Hsla::new(0.0, 0.0, 1.0, 1.0);
const RADIUS: f32 = 24.0;

impl Menu {
    /// Append this frame's quads, back to front.
    pub fn paint(&self, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let palette = Palette {
            accent: self.accents.get(self.theme).copied().flatten(),
        };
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
        self.paint_button(palette, text, out);
        if shown > 0.0 {
            self.paint_panel(palette, shown, text, out);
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
        self.paint_halo(panel, palette, alpha, out);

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
        let (x, y) = self.pointer;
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
        self.paint_header(
            rest,
            palette,
            alpha * enter(0),
            14.0 * (1.0 - enter(0)),
            text,
            out,
        );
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

        let fade = alpha * enter(last + 1);
        let hint = "Esc to close";
        let x = rest.x + (rest.w - text.width(hint, 12.0)) / 2.0;
        let dim = TEXT_DIM.fade(fade);
        text.draw(hint, (x, rest.y + rest.h - 16.0), 12.0, rest.w, dim, out);
    }

    /// Light spilling out from behind the panel, circling it.
    fn paint_halo(&self, panel: Rect, palette: Palette, alpha: f32, out: &mut Vec<Quad>) {
        // Brighter while the panel arrives.
        let burst = 1.0 + 0.8 * (1.0 - smooth(0.2, 1.1, self.age));
        let center = (panel.x + panel.w / 2.0, panel.y + panel.h / 2.0);
        const LIGHTS: usize = 14;
        for index in 0..LIGHTS {
            let turn = index as f32 / LIGHTS as f32;
            let angle = turn * TAU + self.flow * 0.5;
            // On the outline of the panel, in the direction of `angle`.
            let (sin, cos) = angle.sin_cos();
            let reach =
                (panel.w / 2.0 / cos.abs().max(0.001)).min(panel.h / 2.0 / sin.abs().max(0.001));
            let pulse = 0.75 + 0.25 * (self.flow * 2.3 + turn * TAU * 3.0).sin();
            let size = 78.0 * pulse * burst;
            let light = Rect::new(
                center.0 + cos * reach - size / 2.0,
                center.1 + sin * reach - size / 2.0,
                size,
                size,
            );
            let color = palette.at(turn * 2.0 - self.flow * 0.1, 0.34 * alpha);
            out.push(Quad::glow(light, color, 36.0).rounded(size / 2.0));
        }
    }

    fn paint_header(
        &self,
        panel: Rect,
        palette: Palette,
        alpha: f32,
        drop: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let left = panel.x + PADDING;
        let y = panel.y + drop;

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
        text.draw("Dexcord", (title, y + 49.0), 26.0, wide, color, out);
        let enabled = self.rows.iter().filter(|r| r.plugin.enabled).count();
        let summary = format!("{enabled} of {} plugins enabled", self.rows.len());
        let dim = TEXT_DIM.fade(alpha);
        text.draw(&summary, (title, y + 69.0), 13.0, wide, dim, out);

        let line = Rect::new(left, panel.y + HEADER - 14.0, panel.w - PADDING * 2.0, 1.0);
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
        let wide = area.w - 100.0;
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

        let on = row.knob.value;
        let track = Rect::new(area.x + area.w - 62.0, area.y + 17.0, 46.0, 25.0);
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
        let (x, y) = self.pointer;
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
