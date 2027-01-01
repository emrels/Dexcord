//! How the menu looks in one frame.

use super::layout::{HEADER, PADDING};
use super::menu::{Menu, BURST, TURN};
use super::palette::{bump, smooth, Palette, Shift};
use super::quad::{Quad, Rect};
use super::style::{PANEL, RAISED, TEXT, TEXT_DIM, WHITE};
use super::text::TextPainter;
use super::wave::flight::{Flight, CLOSE};

impl Menu {
    fn palette(&self) -> Palette {
        let shift = self.theme_change().map(|done| Shift {
            from: self.themed_from,
            done,
        });
        Palette {
            shift,
            ..self.palette_of(self.theme)
        }
    }

    pub(super) fn palette_of(&self, theme: usize) -> Palette {
        Palette {
            accent: self.accents.get(theme).copied().flatten(),
            shift: None,
        }
    }

    /// Append the quads that go on top of the frame, back to front: all of the
    /// menu while it shows, and only its button while it is closed and the
    /// title bar is there.
    pub fn paint(&self, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let first = out.len();
        let palette = self.palette();
        let flight = self.flight(palette);
        let showing = self.opened || self.folded < CLOSE;
        if showing {
            flight.aura(self.view).paint(out);
        }
        if showing || self.title_bar {
            self.paint_button(&flight, text, out);
        }
        if showing {
            let (fit, scale) = (self.fit(), text.scale());
            let first = out.len();
            text.set_scale(scale * fit);
            flight.paint_wake(out);
            self.paint_panel(&flight, text, out);
            flight.paint_spark_home(out);
            text.set_scale(scale);
            for quad in &mut out[first..] {
                *quad = quad.scaled(fit);
            }
            flight.paint_sparks(out);
        }
        // Last, so that nothing is over it.
        self.consent
            .paint(self.view, self.pointer, palette, text, out);
        // GPUI sorts whatever it is given, seen or not.
        let mut index = 0;
        out.retain(|quad| {
            index += 1;
            index <= first || quad.shows()
        });
    }

    fn paint_button(&self, flight: &Flight, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let surface = flight.palette.tint(RAISED);
        flight.paint_button(surface, self.button_hover.value, out);
        let label = "Dexcord";
        let rest = self.button_rect();
        let x = rest.x + (rest.w - text.width(label, 14.0)) / 2.0;
        text.draw(label, (x, rest.y + 18.0), 14.0, rest.w, TEXT, out);
    }

    /// The panel and its contents, laid out where it rests and then moved to
    /// where it is.
    fn paint_panel(&self, flight: &Flight, text: &mut TextPainter, out: &mut Vec<Quad>) {
        if flight.alpha() <= 0.0 {
            return;
        }
        let first = out.len();
        flight.paint_glass(flight.palette.tint(PANEL), out);
        if flight.legible() {
            self.paint_contents(flight, text, out);
        }
        flight.carry(&mut out[first..]);
    }

    fn paint_contents(&self, flight: &Flight, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let (rest, palette, alpha) = (flight.panel, flight.palette, flight.alpha());
        let last = self.rows.len() + 1;
        let enter = |order: usize| flight.entering(order, last);
        // Turning to a settings page and back slides the contents in.
        let turned = smooth(0.0, TURN, self.turned);
        let inner = self.page.is_some() || self.overview;
        let aside = 32.0 * (1.0 - turned) * if inner { 1.0 } else { -1.0 };
        let alpha = alpha * turned;
        let shifted = |dx: f32, dy: f32, out: &mut [Quad]| {
            for quad in out {
                *quad = quad.transformed((0.0, 0.0), (dx, dy), 1.0);
            }
        };

        let body = out.len();
        let first = out.len();
        if let Some(plugin) = self.page {
            let (shown, down) = enter(1);
            if self.about {
                self.paint_about(plugin, rest, alpha * shown, text, out);
            } else {
                self.paint_page(plugin, rest, palette, alpha * shown, text, out);
            }
            shifted(aside, down, &mut out[first..]);
        } else if self.overview {
            let (shown, down) = enter(1);
            self.paint_holders(rest, alpha * shown, text, out);
            shifted(aside, down, &mut out[first..]);
        } else {
            let enabled = self.rows.iter().filter(|r| r.plugin.enabled).count();
            let summary = format!("{enabled} of {} plugins enabled", self.rows.len());
            let (shown, down) = enter(0);
            self.paint_mark(rest, palette, alpha * shown, out);
            self.paint_header("Dexcord", &summary, 0.0, rest, alpha * shown, text, out);
            if self.offers_holders() {
                let button = Self::holders_button_in(rest);
                self.paint_chip(button, "Permissions", alpha * shown, text, out);
            }
            shifted(aside, down, &mut out[first..]);
            if self.rows.is_empty() {
                let (shown, _) = enter(1);
                let at = (rest.x + PADDING, rest.y + HEADER + 32.0);
                let dim = TEXT_DIM.fade(alpha * shown);
                text.draw("No plugins installed", at, 15.0, rest.w, dim, out);
            }
            for (index, row) in self.rows.iter().enumerate() {
                let (shown, down) = enter(index + 1);
                let area = Self::row_rect(rest, index);
                let first = out.len();
                self.paint_row(row, area, palette, alpha * shown, text, out);
                // A row that is pressed gives a little.
                let pressed = 1.0 - 0.025 * bump(row.switched / (BURST * 0.5));
                let center = (area.x + area.w / 2.0, area.y + area.h / 2.0);
                for quad in &mut out[first..] {
                    *quad = quad.transformed(center, (center.0 + aside, center.1 + down), pressed);
                }
            }
            let (shown, down) = enter(last);
            let first = out.len();
            self.paint_themes(rest, palette, alpha * shown, text, out);
            shifted(aside, down, &mut out[first..]);
        }
        if aside != 0.0 {
            keep_inside(rest, &mut out[body..]);
        }
    }

    /// The menu's mark: a disc of the theme's color with a white dot.
    fn paint_mark(&self, panel: Rect, palette: Palette, alpha: f32, out: &mut Vec<Quad>) {
        let disc = Rect::new(panel.x + PADDING, panel.y + 24.0, 34.0, 34.0);
        out.push(Quad::fill(disc, palette.at(0.0, alpha)).rounded(17.0));
        let dot = Rect::new(disc.x + 12.0, disc.y + 12.0, 10.0, 10.0);
        out.push(Quad::fill(dot, WHITE.fade(alpha)).rounded(5.0));
    }

    /// The title beside the mark, and a line about it. The title stops `beside`
    /// short of the panel's edge, for a button there.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_header(
        &self,
        heading: &str,
        note: &str,
        beside: f32,
        panel: Rect,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let left = panel.x + PADDING + 48.0;
        let wide = panel.w - PADDING * 2.0 - 48.0;
        let color = TEXT.fade(alpha);
        let title = wide - beside;
        text.draw(heading, (left, panel.y + 39.0), 20.0, title, color, out);
        let dim = TEXT_DIM.fade(alpha);
        text.draw(note, (left, panel.y + 56.0), 12.0, wide, dim, out);
    }

    /// The way back from a settings page: a chevron pointing left.
    pub(super) fn paint_back(&self, alpha: f32, out: &mut Vec<Quad>) {
        let area = self.back_rect();
        let (x, y) = self.panel_pointer();
        let lift = if area.contains(x, y) { 1.0 } else { 0.5 };
        out.push(Quad::fill(area, RAISED.fade(lift * alpha)).rounded(15.0));
        let (x, y) = (area.x + 12.0, area.y + area.h / 2.0);
        for step in -5..=5 {
            let at = Rect::new(x + (step as f32).abs(), y + step as f32 - 1.0, 2.0, 2.0);
            out.push(Quad::fill(at, TEXT.fade(alpha)).rounded(1.0));
        }
    }
}

/// Keep what slides sideways from showing past the panel.
fn keep_inside(panel: Rect, quads: &mut [Quad]) {
    for quad in quads {
        if quad.clip.is_none() {
            quad.clip = Some(panel);
        }
    }
}
