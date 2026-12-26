//! How the menu looks in one frame.

use super::aura::Aura;
use super::layout::{HEADER, PADDING};
use super::menu::{Menu, BURST, TURN};
use super::motion::{bump, inflate};
use super::palette::{smooth, Palette, Shift};
use super::quad::{Hsla, Quad, Rect};
use super::style::{PANEL, RAISED, TEXT, TEXT_DIM, WHITE};
use super::text::TextPainter;

const RADIUS: f32 = 24.0;
/// How large the panel has to be, of its resting size, for its contents to be
/// drawn. Squeezed any smaller, thousands of glyph pieces pile onto the same
/// few pixels, and sorting them holds GPUI up for tens of milliseconds a frame.
const LEGIBLE: f32 = 0.7;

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
        let button = self.button_rect();
        let showing = !self.is_only_a_button();
        if showing {
            Aura {
                size: self.view,
                origin: (button.x + button.w / 2.0, button.y + button.h / 2.0),
                palette,
                age: self.age,
                flow: self.flow,
                strength: smooth(0.0, 0.2, self.age),
                folding: self.folding(),
            }
            .paint(out);
        }
        if showing || self.title_bar {
            self.paint_button(palette, text, out);
        }
        if showing {
            let (fit, scale) = (self.fit(), text.scale());
            let first = out.len();
            text.set_scale(scale * fit);
            self.paint_wake(palette, out);
            self.paint_panel(palette, text, out);
            self.paint_spark_home(palette, out);
            text.set_scale(scale);
            for quad in &mut out[first..] {
                *quad = quad.scaled(fit);
            }
            self.paint_sparks(palette, out);
        }
        // GPUI sorts whatever it is given, seen or not.
        let mut index = 0;
        out.retain(|quad| {
            index += 1;
            index <= first || quad.shows()
        });
    }

    fn paint_button(&self, palette: Palette, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let button = self.button_shape();
        let radius = button.h / 2.0;
        // Lit while open, and until it has swallowed the closing light.
        let open = if self.is_open() {
            1.0
        } else {
            1.0 - smooth(0.88, 1.0, self.folding())
        };
        let lit = self.button_hover.value.max(open);
        if lit > 0.0 {
            let halo = palette.at(self.flow * 0.2, 0.6 * lit);
            out.push(Quad::glow(button, halo, 10.0).rounded(radius));
        }
        out.push(Quad::fill(button, palette.tint(RAISED)).rounded(radius));
        if lit > 0.0 {
            let from = palette.at(self.flow * 0.2, lit);
            let to = palette.at(self.flow * 0.2 + 0.3, lit);
            out.push(
                Quad::fill(button, from)
                    .gradient(90.0, from, to)
                    .rounded(radius),
            );
        }
        let label = "Dexcord";
        let rest = self.button_rect();
        let x = rest.x + (rest.w - text.width(label, 14.0)) / 2.0;
        text.draw(label, (x, rest.y + 18.0), 14.0, rest.w, TEXT, out);
    }

    /// The panel and its contents, laid out where it rests and then moved to
    /// where it is.
    fn paint_panel(&self, palette: Palette, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let rest = self.panel_rect();
        let folding = self.folding();
        let alpha = smooth(0.04, 0.3, self.age) * (1.0 - smooth(0.46, 0.6, folding));
        if alpha <= 0.0 {
            return;
        }
        let first = out.len();
        // Folding, its corners round off until it is a drop of light.
        let fold = smooth(0.2, 0.5, folding);
        let radius = RADIUS + (rest.w.min(rest.h) / 2.0 - RADIUS) * fold;

        let shade = Hsla::new(0.68, 0.5, 0.02, 0.6 * alpha);
        out.push(Quad::glow(rest, shade, 28.0).rounded(radius));
        // A gradient a little larger than the panel is its border.
        let edge = inflate(rest, 1.5 + 6.0 * fold);
        // Squared, or it shows through the glass while that is still faint.
        let lit = 0.95 * alpha * alpha * alpha;
        let from = palette.at(self.flow * 0.12, lit);
        let to = palette.at(self.flow * 0.12 + 0.45, lit);
        let turn = (self.flow * 50.0).rem_euclid(360.0);
        out.push(
            Quad::fill(edge, from)
                .gradient(turn, from, to)
                .rounded(radius + 1.5),
        );
        out.push(Quad::fill(rest, palette.tint(PANEL).fade(alpha)).rounded(radius));
        self.paint_sheen(rest, radius, palette, alpha, out);
        // And the whole of it catches light.
        if fold > 0.0 {
            let color = palette.at(self.flow * 0.12 + 0.2, 0.85 * fold * alpha);
            out.push(Quad::glow(rest, color, 34.0).rounded(radius));
            let heart = inflate(rest, -rest.w.min(rest.h) * 0.3);
            out.push(Quad::glow(heart, WHITE.fade(0.7 * fold * alpha), 46.0).rounded(radius));
        }

        // A soft light that follows the pointer across the glass.
        let (x, y) = self.panel_pointer();
        if self.is_open() && rest.contains(x, y) {
            let spot = Rect::new(x - 40.0, y - 40.0, 80.0, 80.0);
            let color = palette.at(x / self.view.0 + self.flow * 0.1, 0.16 * alpha);
            out.push(Quad::glow(spot, color, 46.0).rounded(40.0).clipped(rest));
        }

        let pose = self.pose();
        if pose.scale >= LEGIBLE {
            self.paint_contents(rest, palette, alpha, text, out);
        }

        let from = (rest.x + rest.w / 2.0, rest.y + rest.h / 2.0);
        for quad in &mut out[first..] {
            *quad = quad.transformed(from, pose.center, pose.scale);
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
        let folding = self.folding();
        let last = self.rows.len() + 1;
        // Contents rise into place one after another, and leave the other way
        // round: how much of part `order` shows, and how far below it sits.
        let enter = |order: usize| {
            let start = 0.45 + 0.055 * order as f32;
            let come = smooth(start, start + 0.35, self.age);
            let start = 0.025 * last.saturating_sub(order) as f32;
            let go = smooth(start, start + 0.16, folding);
            (come * (1.0 - go), 20.0 * (1.0 - come) - 14.0 * go)
        };
        // Turning to a settings page and back slides the contents in.
        let turned = smooth(0.0, TURN, self.turned);
        let aside = 32.0 * (1.0 - turned) * if self.page.is_some() { 1.0 } else { -1.0 };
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
            self.paint_page(plugin, rest, palette, alpha * shown, text, out);
            shifted(aside, down, &mut out[first..]);
        } else {
            let enabled = self.rows.iter().filter(|r| r.plugin.enabled).count();
            let summary = format!("{enabled} of {} plugins enabled", self.rows.len());
            let (shown, down) = enter(0);
            self.paint_mark(rest, palette, alpha * shown, out);
            self.paint_header("Dexcord", &summary, rest, alpha * shown, text, out);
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
                self.paint_row((index, row), area, palette, alpha * shown, text, out);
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
        let (shown, down) = enter(0);
        let first = out.len();
        self.paint_sound(rest, palette, alpha * shown, out);
        shifted(0.0, down, &mut out[first..]);
    }

    /// Light falling on the top of the glass: a wash of color behind the
    /// header and a bright line along the edge.
    fn paint_sheen(
        &self,
        panel: Rect,
        radius: f32,
        palette: Palette,
        alpha: f32,
        out: &mut Vec<Quad>,
    ) {
        let band = Rect::new(panel.x, panel.y, panel.w, HEADER + 40.0);
        let color = palette.at(self.flow * 0.12 + 0.1, 0.16 * alpha);
        out.push(
            Quad::fill(band, color)
                .gradient(180.0, color, color.fade(0.0))
                .rounded(radius),
        );
        let half = panel.w / 2.0 - radius;
        let edge = Rect::new(panel.x + radius, panel.y + 1.0, half, 1.0);
        let (bright, clear) = (WHITE.fade(0.28 * alpha), WHITE.fade(0.0));
        out.push(Quad::fill(edge, clear).gradient(90.0, clear, bright));
        let edge = Rect::new(edge.x + half, edge.y, half, 1.0);
        out.push(Quad::fill(edge, bright).gradient(90.0, bright, clear));
    }

    /// A small orb of light, the menu's mark.
    fn paint_mark(&self, panel: Rect, palette: Palette, alpha: f32, out: &mut Vec<Quad>) {
        let orb = Rect::new(panel.x + PADDING, panel.y + 24.0, 34.0, 34.0);
        let from = palette.at(self.flow * 0.25, alpha);
        let to = palette.at(self.flow * 0.25 + 0.4, alpha);
        out.push(Quad::glow(orb, from.fade(0.8), 12.0).rounded(17.0));
        let turn = (self.flow * 90.0).rem_euclid(360.0);
        out.push(Quad::fill(orb, from).gradient(turn, from, to).rounded(17.0));
        let core = Rect::new(orb.x + 10.0, orb.y + 10.0, 14.0, 14.0);
        out.push(Quad::glow(core, WHITE.fade(0.85 * alpha), 4.0).rounded(7.0));
    }

    /// The title beside the mark, and a line about it.
    pub(super) fn paint_header(
        &self,
        heading: &str,
        note: &str,
        panel: Rect,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let left = panel.x + PADDING + 48.0;
        let wide = panel.w - PADDING * 2.0 - 88.0;
        let color = TEXT.fade(alpha);
        text.draw(heading, (left, panel.y + 39.0), 20.0, wide, color, out);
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

    /// The sound switch: a speaker, with waves while sounds are on and a cross
    /// while they are off.
    fn paint_sound(&self, panel: Rect, palette: Palette, alpha: f32, out: &mut Vec<Quad>) {
        let area = self.sound_rect(panel);
        let (x, y) = self.panel_pointer();
        if area.contains(x, y) {
            out.push(Quad::fill(area, RAISED.fade(alpha)).rounded(15.0));
        }
        let color = if self.sound { TEXT } else { TEXT_DIM }.fade(alpha);
        let (x, y) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        let mut bar = |dx: f32, width: f32, height: f32, color: Hsla| {
            let at = Rect::new(x + dx, y - height / 2.0, width, height);
            out.push(Quad::fill(at, color).rounded(width / 2.0));
        };
        bar(-8.0, 3.0, 6.0, color);
        bar(-5.0, 1.5, 8.0, color);
        bar(-3.5, 1.5, 11.0, color);
        bar(-2.0, 1.5, 14.0, color);
        if self.sound {
            let wave = palette.at(self.flow * 0.15, alpha);
            bar(2.5, 1.8, 6.0, wave);
            bar(6.0, 1.8, 11.0, wave);
        } else {
            for step in -3..=3 {
                for dy in [step, -step] {
                    let at = Rect::new(x + 4.5 + step as f32, y - 0.8 + dy as f32, 1.6, 1.6);
                    out.push(Quad::fill(at, color));
                }
            }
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
