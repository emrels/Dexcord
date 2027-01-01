//! How the menu looks in one frame.

use super::layout::{HEADER, PADDING};
use super::menu::{Menu, BURST, TURN};
use super::palette::{bump, smooth, Palette, Shift};
use super::quad::{Quad, Rect};
use super::style::{CHIP, FAINT, HOVER, TEXT};
use super::text::TextPainter;
use super::unfold::BUTTON_RADIUS;

/// Where the title of a page with a way back starts.
const BESIDE_BACK: f32 = 50.0;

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
        let showing = self.opened || self.shown > 0.0;
        if showing {
            self.paint_shape(out);
        }
        if showing || self.title_bar {
            self.paint_button(showing, text, out);
        }
        if showing {
            self.paint_box(palette, text, out);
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

    /// The button's label, and its own face while it is closed.
    fn paint_button(&self, showing: bool, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let button = self.button_rect();
        if !showing {
            let face = HOVER.mix(CHIP, self.button_hover.value);
            out.push(Quad::fill(button, face).rounded(BUTTON_RADIUS));
        }
        let label = "Dexcord";
        let x = button.x + (button.w - text.width(label, 14.0)) / 2.0;
        text.draw(label, (x, button.y + 18.0), 14.0, button.w, TEXT, out);
    }

    /// What is in the box: laid out where the panel rests, and seen only as far
    /// as the box has come.
    fn paint_box(&self, palette: Palette, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let out_by = self.unfolded();
        let alpha = smooth(0.35, 1.0, out_by);
        if alpha <= 0.0 {
            return;
        }
        let (fit, scale, boxed) = (self.fit(), text.scale(), self.box_rect());
        let first = out.len();
        text.set_scale(scale * fit);
        self.paint_contents(self.panel_rect(), palette, alpha, text, out);
        text.set_scale(scale);
        for quad in &mut out[first..] {
            *quad = quad.scaled(fit);
            if out_by < 1.0 {
                quad.clip = Some(quad.clip.map_or(boxed, |clip| clip.intersect(boxed)));
            }
        }
    }

    fn paint_contents(
        &self,
        rest: Rect,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        // Turning to a settings page and back slides the contents in.
        let turned = smooth(0.0, TURN, self.turned);
        let inner = self.page.is_some() || self.overview;
        let aside = 32.0 * (1.0 - turned) * if inner { 1.0 } else { -1.0 };
        let alpha = alpha * turned;
        let shifted = |out: &mut [Quad]| {
            for quad in out {
                *quad = quad.transformed((0.0, 0.0), (aside, 0.0), 1.0);
            }
        };

        let first = out.len();
        if let Some(plugin) = self.page {
            if self.about {
                self.paint_about(plugin, rest, alpha, text, out);
            } else {
                self.paint_page(plugin, rest, palette, alpha, text, out);
            }
            shifted(&mut out[first..]);
        } else if self.overview {
            self.paint_holders(rest, alpha, text, out);
            shifted(&mut out[first..]);
        } else {
            let enabled = self.rows.iter().filter(|r| r.plugin.enabled).count();
            let summary = format!("{enabled} of {} enabled", self.rows.len());
            self.paint_header("Plugins", &summary, 0.0, rest, alpha, text, out);
            if self.offers_holders() {
                let button = Self::holders_button_in(rest);
                self.paint_chip(button, "Permissions", alpha, text, out);
            }
            shifted(&mut out[first..]);
            if self.rows.is_empty() {
                let at = (rest.x + PADDING, rest.y + HEADER + 32.0);
                let dim = FAINT.fade(alpha);
                text.draw("No plugins installed", at, 14.0, rest.w, dim, out);
            }
            for (index, row) in self.rows.iter().enumerate() {
                let area = Self::row_rect(rest, index);
                let first = out.len();
                self.paint_row(row, area, palette, alpha, text, out);
                // A row that is pressed gives a little.
                let pressed = 1.0 - 0.025 * bump(row.switched / (BURST * 0.5));
                let center = (area.x + area.w / 2.0, area.y + area.h / 2.0);
                for quad in &mut out[first..] {
                    *quad = quad.transformed(center, (center.0 + aside, center.1), pressed);
                }
            }
            let first = out.len();
            self.paint_themes(rest, alpha, text, out);
            shifted(&mut out[first..]);
        }
        if aside != 0.0 {
            keep_inside(rest, &mut out[first..]);
        }
    }

    /// The title of what shows, and a line about it. The title stops `beside`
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
        let back = self.page.is_some() || self.overview;
        let left = panel.x + if back { BESIDE_BACK } else { PADDING };
        let wide = panel.x + panel.w - PADDING - left;
        let color = TEXT.fade(alpha);
        text.draw(
            heading,
            (left, panel.y + 28.0),
            15.0,
            wide - beside,
            color,
            out,
        );
        let dim = FAINT.fade(alpha);
        text.draw(note, (left, panel.y + 46.0), 12.0, wide, dim, out);
    }

    /// The way back from a settings page: a chevron pointing left.
    pub(super) fn paint_back(&self, alpha: f32, out: &mut Vec<Quad>) {
        let area = self.back_rect();
        let (x, y) = self.panel_pointer();
        let face = if area.contains(x, y) { CHIP } else { HOVER };
        out.push(Quad::fill(area, face.fade(alpha)).rounded(8.0));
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
