//! Where everything of the menu sits, in logical pixels.

use super::menu::Menu;
use super::quad::Rect;
use super::sections::Section;
use super::themes_page::CARD;

pub(super) const PANEL_WIDTH: f32 = 360.0;
/// From the panel's edge to its tiles and rows, and between two of them.
pub(super) const INSET: f32 = 8.0;
pub(super) const GAP: f32 = 8.0;
/// Height of a tile, and of the bar it turns into.
pub(super) const TILE: f32 = 56.0;
pub(super) const BAR: f32 = 44.0;
/// Where what is under the bar begins.
pub(super) const HEADER: f32 = 60.0;
pub(super) const ROW: f32 = 56.0;
pub(super) const PADDING: f32 = 16.0;
/// Least distance between the panel and the window's edges.
const MARGIN: f32 = 12.0;
/// From the button down to the panel: the length of what joins them.
pub(super) const NECK: f32 = 10.0;
/// Room kept between the title bar and what is shrunk to fit below it.
pub(super) const TITLE_BAR_GAP: f32 = 12.0;
const BOTTOM: f32 = 8.0;
const BUTTON: Rect = Rect::new(0.0, 4.0, 88.0, 26.0);
/// Room left for Discord's inbox, help and caption buttons, and for the same
/// gap before inbox as there is between it and help.
const CAPTION_BUTTONS: f32 = 204.0;

impl Menu {
    /// Where the title bar button sits in a window `width` pixels wide.
    pub fn button_in(width: f32) -> Rect {
        Rect {
            x: (width - CAPTION_BUTTONS - BUTTON.w).max(0.0),
            ..BUTTON
        }
    }

    /// Where the title bar button sits.
    pub fn button_rect(&self) -> Rect {
        Self::button_in(self.view.0)
    }

    /// How much the panel is shrunk to fit a window too low for it: enough
    /// for the highest of its parts, so that nothing changes size between
    /// them. The panel and everything on it is laid out before shrinking: a
    /// point of the window is that point divided by this in the panel's terms.
    pub fn fit(&self) -> f32 {
        let room = self.view.1 - self.panel_top() - MARGIN;
        let parts = Section::ALL.map(|section| self.height_of(Some(section)));
        let highest = parts.into_iter().fold(self.height_of(None), f32::max);
        (room / highest).clamp(0.1, 1.0)
    }

    /// The pointer in the panel's terms.
    pub(super) fn panel_pointer(&self) -> (f32, f32) {
        let fit = self.fit();
        (self.pointer.0 / fit, self.pointer.1 / fit)
    }

    /// The height of the panel for what shows now.
    pub(super) fn panel_height(&self) -> f32 {
        self.height_of(self.section)
    }

    fn height_of(&self, section: Option<Section>) -> f32 {
        match section {
            None => INSET * 2.0 + TILE,
            Some(Section::Plugins) => {
                let about = (self.page.filter(|_| self.about)).and_then(|at| self.rows.get(at));
                let about = about.map_or(0.0, |row| HEADER + row.plugin.details.height() + BOTTOM);
                self.plugins_height().max(about)
            }
            Some(Section::Themes) => {
                let lines = self.themes.len().div_ceil(2).max(1);
                HEADER + (CARD + GAP) * lines as f32
            }
            Some(Section::Settings) => self.preferences_height() + BOTTOM,
        }
    }

    /// The height of the plugins but for the page about one, which may be
    /// longer: the list and the other pages do not grow for its text.
    fn plugins_height(&self) -> f32 {
        let list = HEADER + ROW * self.rows.len().max(1) as f32 + BOTTOM;
        // One size for every page, so nothing moves under the pointer.
        list.max(HEADER + self.pages_height() + BOTTOM)
    }

    /// Where the panel begins: under the button and its neck.
    fn panel_top(&self) -> f32 {
        let button = self.button_rect();
        button.y + button.h + NECK
    }

    /// Where the open panel rests, under the title bar: centred below the
    /// button, as far as [`MARGIN`] from the window's edges allows.
    pub fn panel_rect(&self) -> Rect {
        let fit = self.fit();
        let button = self.button_rect();
        let right = self.view.0 - MARGIN;
        let width = PANEL_WIDTH.min((right - MARGIN) / fit);
        let shown = width * fit;
        let x = (button.x + button.w / 2.0 - shown / 2.0)
            .min(right - shown)
            .max(MARGIN);
        Rect::new(
            (x / fit).round(),
            self.panel_top() / fit,
            width,
            self.panel_height(),
        )
    }

    pub(super) fn row_rect(panel: Rect, index: usize) -> Rect {
        Rect::new(
            panel.x + INSET,
            panel.y + HEADER + ROW * index as f32,
            panel.w - INSET * 2.0,
            ROW - 4.0,
        )
    }
}
