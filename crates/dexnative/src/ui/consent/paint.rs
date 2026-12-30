//! How the question looks.

use super::{reason_lines, wrap, Consent, ConsentRequest, Sheet, ACROSS, LINE, PADDING, PER_LINE};
use crate::ui::palette::Palette;
use crate::ui::quad::{Hsla, Quad, Rect};
use crate::ui::style::{PANEL, RAISED, TEXT, TEXT_DIM, TRACK, WHITE};
use crate::ui::text::TextPainter;

const SHADE: Hsla = Hsla::new(0.68, 0.4, 0.02, 0.72);
const AMBER: Hsla = Hsla::new(0.11, 0.9, 0.62, 1.0);
const GREEN: Hsla = Hsla::new(0.39, 0.55, 0.42, 1.0);

impl Consent {
    /// Append the question to `out`, over a shade of the whole window.
    pub(crate) fn paint(
        &self,
        view: (f32, f32),
        pointer: (f32, f32),
        palette: Palette,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let (Some(request), Some(sheet)) = (self.asking(), self.sheet(view)) else {
            return;
        };
        out.push(Quad::fill(Rect::new(0.0, 0.0, view.0, view.1), SHADE));
        let scale = text.scale();
        text.set_scale(scale * sheet.fit);
        let first = out.len();
        let pointer = (pointer.0 / sheet.fit, pointer.1 / sheet.fit);
        self.paint_card(request, &sheet, pointer, palette, text, out);
        text.set_scale(scale);
        for quad in &mut out[first..] {
            *quad = quad.scaled(sheet.fit);
        }
    }

    fn paint_card(
        &self,
        request: &ConsentRequest,
        sheet: &Sheet,
        pointer: (f32, f32),
        palette: Palette,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let card = sheet.card;
        out.push(
            Quad::fill(card, palette.tint(PANEL).fade(1.0))
                .rounded(20.0)
                .bordered(1.0, palette.at(0.0, 0.8)),
        );
        let left = card.x + PADDING;
        let wide = card.w - PADDING * 2.0;
        let heading = format!("Allow {}?", request.plugin);
        text.draw(&heading, (left, card.y + 36.0), 20.0, wide, TEXT, out);
        let note = match self.pending.len() {
            _ if self.reviewing() => "Choose what this plugin may do.".to_string(),
            1 => "A Dexcord question. The plugin does not run until you allow it.".to_string(),
            count => format!("A Dexcord question, the first of {count}. Esc decides later."),
        };
        text.draw(&note, (left, card.y + 57.0), 12.0, wide, TEXT_DIM, out);

        for ((asked, (block, switch)), on) in
            (request.asked.iter().zip(&sheet.blocks)).zip(&self.on)
        {
            out.push(Quad::fill(*block, palette.tint(RAISED).fade(0.7)).rounded(12.0));
            if asked.sensitive {
                let bar = Rect::new(block.x + 6.0, block.y + 9.0, 3.0, block.h - 18.0);
                out.push(Quad::fill(bar, AMBER).rounded(1.5));
            }
            let mut baseline = block.y + 23.0;
            for line in wrap(&asked.line(), PER_LINE) {
                let at = (block.x + 18.0, baseline);
                text.draw(&line, at, 14.0, block.w - 82.0, TEXT, out);
                baseline += LINE;
            }
            for line in reason_lines(asked) {
                let at = (block.x + 18.0, baseline);
                text.draw(&line, at, 12.0, block.w - 82.0, TEXT_DIM, out);
                baseline += LINE;
            }
            match switch {
                Some(switch) => paint_switch(*switch, *on, palette, out),
                None => {
                    let at = (block.x + block.w - 58.0, block.y + 23.0);
                    text.draw("needed", at, 11.0, 52.0, TEXT_DIM, out);
                }
            }
        }
        for (warning, area) in request.warnings.iter().zip(&sheet.warnings) {
            let mut baseline = area.y + 14.0;
            for line in wrap(warning, ACROSS) {
                text.draw(&line, (area.x, baseline), 12.0, area.w, AMBER, out);
                baseline += LINE;
            }
        }
        if let Some(row) = sheet.tick {
            let square = Rect::new(row.x, row.y + 5.0, 18.0, 18.0);
            let fill = if self.ticked { GREEN } else { TRACK };
            out.push(
                Quad::fill(square, fill)
                    .rounded(5.0)
                    .bordered(1.0, TEXT_DIM),
            );
            if self.ticked {
                paint_check(square, out);
            }
            let label = "I understand what this lets the plugin do";
            let at = (row.x + 28.0, row.y + 19.0);
            text.draw(label, at, 13.0, row.w - 28.0, TEXT, out);
        }

        let no = if self.reviewing() {
            "Cancel"
        } else {
            "Don't allow"
        };
        button(sheet.refuse, no, RAISED, true, pointer, text, out);
        let label = match self.wait_left().ceil() as u32 {
            // The short wait on a plain request is not counted out loud.
            seconds if seconds > 0 && self.sensitive() => format!("Allow ({seconds})"),
            _ => "Allow".to_string(),
        };
        let can = self.can_allow();
        button(sheet.allow, &label, GREEN, can, pointer, text, out);
    }
}

fn button(
    area: Rect,
    label: &str,
    color: Hsla,
    live: bool,
    pointer: (f32, f32),
    text: &mut TextPainter,
    out: &mut Vec<Quad>,
) {
    let over = live && area.contains(pointer.0, pointer.1);
    let strength = match (live, over) {
        (false, _) => 0.3,
        (true, false) => 0.85,
        (true, true) => 1.0,
    };
    out.push(Quad::fill(area, color.fade(strength)).rounded(area.h / 2.0));
    let left = area.x + (area.w - text.width(label, 14.0)) / 2.0;
    let ink = if live { TEXT } else { TEXT_DIM };
    let at = (left, area.y + area.h / 2.0 + 5.0);
    text.draw(label, at, 14.0, area.w, ink, out);
}

fn paint_switch(track: Rect, on: bool, palette: Palette, out: &mut Vec<Quad>) {
    let fill = if on { palette.at(0.0, 1.0) } else { TRACK };
    out.push(Quad::fill(track, fill).rounded(track.h / 2.0));
    let size = track.h - 6.0;
    let x = if on {
        track.x + track.w - 3.0 - size
    } else {
        track.x + 3.0
    };
    let knob = Rect::new(x, track.y + 3.0, size, size);
    out.push(Quad::fill(knob, WHITE).rounded(size / 2.0));
}

/// A tick mark of small squares.
fn paint_check(square: Rect, out: &mut Vec<Quad>) {
    let points = [(4, 9), (5, 10), (6, 11), (7, 12), (8, 11), (9, 10), (10, 9)];
    let rise = [(11, 8), (12, 7), (13, 6)];
    for (x, y) in points.into_iter().chain(rise) {
        let at = Rect::new(square.x + x as f32, square.y + y as f32 - 1.0, 2.0, 2.0);
        out.push(Quad::fill(at, WHITE).rounded(1.0));
    }
}
