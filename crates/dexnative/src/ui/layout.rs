//! Where everything of the menu sits, in logical pixels.

use super::menu::Menu;
use super::quad::Rect;

pub(super) const PANEL_WIDTH: f32 = 360.0;
pub(super) const HEADER: f32 = 60.0;
pub(super) const ROW: f32 = 56.0;
pub(super) const PADDING: f32 = 16.0;
/// Least distance between the panel and the window's edges.
const MARGIN: f32 = 12.0;
/// From the button down to the panel: the length of what joins them.
pub(super) const NECK: f32 = 10.0;
/// Room kept between the title bar and what is shrunk to fit below it.
pub(super) const TITLE_BAR_GAP: f32 = 12.0;
/// Theme swatches: their size, the step between two and between two lines.
const SWATCH: f32 = 22.0;
const SWATCH_STEP: f32 = 36.0;
const SWATCH_LINE: f32 = 34.0;
/// The tray they sit in: the gap above it, its height with one line of
/// swatches, and the room its label takes.
const TRAY_GAP: f32 = 10.0;
const TRAY: f32 = 44.0;
const TRAY_LABEL: f32 = 100.0;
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

    /// How much the panel is shrunk to fit a window too low for it. The panel
    /// and everything on it is laid out before shrinking: a point of the window
    /// is that point divided by this in the panel's terms.
    pub fn fit(&self) -> f32 {
        let room = self.view.1 - self.panel_top() - MARGIN;
        (room / self.panel_height()).clamp(0.1, 1.0)
    }

    /// The pointer in the panel's terms.
    pub(super) fn panel_pointer(&self) -> (f32, f32) {
        let fit = self.fit();
        (self.pointer.0 / fit, self.pointer.1 / fit)
    }

    pub(super) fn panel_height(&self) -> f32 {
        let about = (self.page.filter(|_| self.about)).and_then(|page| self.rows.get(page));
        let about = about.map_or(0.0, |row| HEADER + row.plugin.details.height() + BOTTOM);
        self.settled_height().max(about)
    }

    /// The height of the panel but for the page about a plugin, which may be
    /// longer: the list and the other pages do not grow for its text.
    fn settled_height(&self) -> f32 {
        let mut height = HEADER + ROW * self.rows.len().max(1) as f32 + BOTTOM;
        if !self.themes.is_empty() {
            height += TRAY_GAP + self.tray_height(PANEL_WIDTH);
        }
        // One size for every page, so nothing moves under the pointer.
        height.max(HEADER + self.pages_height() + BOTTOM)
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
            panel.x + 8.0,
            panel.y + HEADER + ROW * index as f32,
            panel.w - 16.0,
            ROW - 4.0,
        )
    }

    /// Where the theme swatches' tray sits, below the plugin rows.
    pub(super) fn tray_rect(&self, panel: Rect) -> Rect {
        Rect::new(
            panel.x + 8.0,
            panel.y + HEADER + ROW * self.rows.len().max(1) as f32 + TRAY_GAP,
            panel.w - 16.0,
            self.tray_height(panel.w),
        )
    }

    fn tray_height(&self, panel_width: f32) -> f32 {
        let lines = self.themes.len().div_ceil(swatches_per_line(panel_width));
        TRAY + SWATCH_LINE * lines.saturating_sub(1) as f32
    }

    /// Where the swatch of theme `index` is drawn.
    pub fn theme_rect(&self, index: usize) -> Rect {
        self.chip_rect(self.panel_rect(), index)
    }

    /// Swatches line up against the right end of their tray.
    pub(super) fn chip_rect(&self, panel: Rect, index: usize) -> Rect {
        let tray = self.tray_rect(panel);
        let per_line = swatches_per_line(panel.w);
        let columns = self.themes.len().min(per_line).max(1);
        let wide = SWATCH_STEP * (columns - 1) as f32 + SWATCH;
        Rect::new(
            tray.x + tray.w - 14.0 - wide + SWATCH_STEP * (index % per_line) as f32,
            tray.y + (TRAY - SWATCH) / 2.0 + SWATCH_LINE * (index / per_line) as f32,
            SWATCH,
            SWATCH,
        )
    }
}

fn swatches_per_line(panel_width: f32) -> usize {
    let room = panel_width - PADDING * 2.0 - TRAY_LABEL + SWATCH_STEP - SWATCH;
    ((room / SWATCH_STEP) as usize).max(1)
}
