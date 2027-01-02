//! The menu's three parts. Open, it shows a tile for each; the one pressed
//! grows into a bar across all three, and the panel stretches down to hold
//! what belongs under it.

use super::brush::BRUSH;
use super::layout::{BAR, GAP, INSET, TILE};
use super::menu::{Menu, TURN};
use super::palette::smooth;
use super::quad::{Quad, Rect};
use super::text::TextPainter;
use super::unfold::Bounce;

/// Seconds after which everything under a newly opened bar has arrived.
pub(super) const ENTERED: f32 = 0.5;
/// When the first part under the bar sets off, how long after it the next one
/// does, and how long each takes.
const FIRST: f32 = 0.08;
const NEXT: f32 = 0.026;
const RISE: f32 = 0.14;
/// Size of a tile's icon, on the tile and on the bar.
const ICON: f32 = 26.0;
const BAR_ICON: f32 = 22.0;
/// Glyphs of Segoe MDL2 Assets; the brush is drawn by Dexcord.
const PUZZLE: char = '\u{ea86}';
const GEAR: char = '\u{e713}';
const CHEVRON_UP: &str = "\u{e70e}";

/// One of the three parts of the menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Plugins,
    Themes,
    Settings,
}

impl Section {
    /// In the order of their tiles.
    pub const ALL: [Self; 3] = [Self::Plugins, Self::Themes, Self::Settings];

    pub fn title(self) -> &'static str {
        match self {
            Self::Plugins => "Plugins",
            Self::Themes => "Themes",
            Self::Settings => "Settings",
        }
    }

    fn icon(self) -> char {
        match self {
            Self::Plugins => PUZZLE,
            Self::Themes => BRUSH,
            Self::Settings => GEAR,
        }
    }
}

impl Menu {
    /// The part that is open, if not the three tiles.
    pub fn section(&self) -> Option<Section> {
        self.section
    }

    /// Where the tile of `section` sits while none is open.
    pub fn tile_rect(&self, section: Section) -> Rect {
        Self::tile_in(self.panel_rect(), section)
    }

    /// Where the bar of the open part sits. A press on it goes one level up.
    pub fn bar_rect(&self) -> Rect {
        Self::bar_in(self.panel_rect())
    }

    pub(super) fn tile_in(panel: Rect, section: Section) -> Rect {
        let width = (panel.w - INSET * 2.0 - GAP * 2.0) / 3.0;
        Rect::new(
            panel.x + INSET + (width + GAP) * section as usize as f32,
            panel.y + INSET,
            width,
            TILE,
        )
    }

    pub(super) fn bar_in(panel: Rect) -> Rect {
        Rect::new(panel.x + INSET, panel.y + INSET, panel.w - INSET * 2.0, BAR)
    }

    pub(super) fn enter(&mut self, section: Section) {
        // Another part that is still folding up is not taken over half way.
        if section != self.shown {
            self.morph = Bounce::at(0.0);
        }
        self.section = Some(section);
        self.shown = section;
        self.entered = 0.0;
        self.turn_to(None);
        self.turned = TURN;
    }

    /// Back by one: from a page about a plugin to its settings, from those or
    /// the list of permissions to the plugins, and from a part to the tiles.
    pub(super) fn up(&mut self) {
        if self.about {
            self.turn_to(self.page);
        } else if self.page.is_some() || self.overview {
            self.turn_to(None);
        } else {
            self.section = None;
        }
    }

    /// How much of part `order` of what is under the bar shows, and how far
    /// below its place it still is.
    pub(super) fn under_bar(&self, order: usize) -> (f32, f32) {
        // Leaving, all of it goes at once.
        let staggered = match self.section {
            Some(_) => {
                let start = FIRST + NEXT * order.min(9) as f32;
                smooth(start, start + RISE, self.entered)
            }
            None => 1.0,
        };
        let come = self.arrived(0).0 * staggered * smooth(0.25, 0.8, self.morph.value);
        (come, 12.0 * (1.0 - come))
    }

    /// The tiles, and the one of them that has become a bar.
    pub(super) fn paint_tiles(&self, rest: Rect, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let open = self.morph.value.clamp(0.0, 1.0);
        let turning = self.section.is_some() || open > 0.0;
        for (order, section) in Section::ALL.into_iter().enumerate() {
            if !turning || section != self.shown {
                let (come, down) = self.arrived(order);
                let alpha = come * (1.0 - smooth(0.0, 0.35, open));
                if alpha > 0.0 {
                    let mut tile = Self::tile_in(rest, section);
                    tile.y += down;
                    self.paint_tile(section, tile, alpha, text, out);
                }
            }
        }
        if turning {
            self.paint_bar(rest, text, out);
        }
    }

    fn paint_tile(
        &self,
        section: Section,
        tile: Rect,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let lift = self.tile_hover[section as usize].value;
        let face = self.tones.hover.mix_rgb(self.tones.chip, lift);
        let fill = Quad::fill(tile, face.fade(alpha)).rounded(12.0);
        out.push(fill.bordered(1.0, self.tones.edge.fade(alpha)));
        let at = (
            tile.x + (tile.w - ICON) / 2.0,
            tile.y + (tile.h + ICON) / 2.0 - 2.0 * lift,
        );
        let color = self.tones.text.fade(alpha);
        text.draw(&section.icon().to_string(), at, ICON, tile.w, color, out);
    }

    /// The tile of the open part, `morph` of the way to lying across the top.
    fn paint_bar(&self, rest: Rect, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let section = self.shown;
        // A little past the bar and back onto it.
        let t = self.morph.value.clamp(0.0, 1.03);
        let open = t.min(1.0);
        let (tile, bar) = (Self::tile_in(rest, section), Self::bar_in(rest));
        let between = |from: f32, to: f32| from + (to - from) * t;
        let area = Rect::new(
            between(tile.x, bar.x),
            bar.y,
            between(tile.w, bar.w),
            between(tile.h, bar.h),
        );
        let (come, _) = self.arrived(0);
        let (x, y) = self.panel_pointer();
        let over = self.section.is_some() && bar.contains(x, y);
        let lift = if over { 0.5 } else { 0.0 };
        let face = self.tones.hover.mix_rgb(self.tones.chip, lift);
        let fill = Quad::fill(area, face.fade(come)).rounded(12.0);
        out.push(fill.bordered(1.0, self.tones.edge.fade(come)));

        // A page further in writes its own title on the bar, with the way back.
        if self.page.is_some() || self.overview {
            return;
        }
        let color = self.tones.text.fade(come);
        // The icon is at its place early, clear of the words that come after.
        let gone = smooth(0.0, 0.8, open);
        let slid = |from: f32, to: f32| from + (to - from) * gone;
        // Sizes in half pixels, not to rasterize a glyph for every frame.
        let size = (slid(ICON, BAR_ICON) * 2.0).round() / 2.0;
        let icon = (
            slid(tile.x + (tile.w - ICON) / 2.0, bar.x + 14.0),
            slid(
                tile.y + (tile.h + ICON) / 2.0,
                bar.y + (bar.h + BAR_ICON) / 2.0,
            ),
        );
        let glyph = section.icon().to_string();
        text.draw(&glyph, icon, size, bar.w, color, out);

        let late = come * smooth(0.7, 1.0, open);
        let named = self.tones.text.fade(late);
        let at = (bar.x + 46.0, bar.y + 19.0);
        text.draw(section.title(), at, 15.0, bar.w, named, out);
        let at = (bar.x + 46.0, bar.y + 35.0);
        let note = self.note_of(section);
        let dim = self.tones.faint.fade(late);
        text.draw(&note, at, 12.0, bar.w - 180.0, dim, out);
        // A press on the bar folds the part back up.
        let at = (area.x + area.w - 26.0, bar.y + bar.h / 2.0 + 6.0);
        text.draw(CHEVRON_UP, at, 12.0, 14.0, dim, out);
        if section == Section::Plugins && self.offers_holders() {
            let button = Self::holders_button_in(rest);
            self.paint_chip(button, "Permissions", late, text, out);
        }
    }

    /// The line under the bar's title.
    fn note_of(&self, section: Section) -> String {
        match section {
            Section::Plugins => {
                let enabled = self.rows.iter().filter(|r| r.plugin.enabled).count();
                format!("{enabled} of {} enabled", self.rows.len())
            }
            Section::Themes => {
                let name = self.themes.get(self.theme);
                name.cloned().unwrap_or_default()
            }
            Section::Settings => "Apply when Discord next starts".to_string(),
        }
    }
}
