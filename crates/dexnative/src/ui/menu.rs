//! The Dexcord management menu: state, animation, layout and painting.
//!
//! Pure logic in device pixels; it knows nothing about how quads reach Discord.

use super::quad::{Hsla, Quad, Rect};
use super::ripple::Ripple;
use super::text::TextPainter;

const PANEL_WIDTH: f32 = 420.0;
const HEADER: f32 = 64.0;
const ROW: f32 = 64.0;
const PADDING: f32 = 20.0;
/// Theme buttons: how many share a line, and the height of each line.
const PER_LINE: usize = 3;
const CHIP_LINE: f32 = 36.0;
const THEME_LABEL: f32 = 30.0;
const BUTTON: Rect = Rect::new(0.0, 4.0, 88.0, 26.0);
/// Room left for Discord's help button and the window's caption buttons.
const CAPTION_BUTTONS: f32 = 190.0;

const SURFACE: Hsla = Hsla::new(0.66, 0.08, 0.11, 0.98);
const RAISED: Hsla = Hsla::new(0.66, 0.08, 0.16, 1.0);
const OUTLINE: Hsla = Hsla::new(0.66, 0.10, 0.28, 1.0);
const ACCENT: Hsla = Hsla::new(0.652, 0.86, 0.65, 1.0);
const MUTED_TRACK: Hsla = Hsla::new(0.66, 0.06, 0.32, 1.0);
const TEXT: Hsla = Hsla::new(0.0, 0.0, 0.96, 1.0);
const TEXT_DIM: Hsla = Hsla::new(0.66, 0.06, 0.66, 1.0);
const WHITE: Hsla = Hsla::new(0.0, 0.0, 1.0, 1.0);

/// A plugin as the menu shows it.
#[derive(Debug, Clone)]
pub struct PluginRow {
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

/// Something the user asked for that the host has to carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    SetEnabled {
        name: String,
        enabled: bool,
    },
    /// Index into the names given to [`Menu::with_themes`].
    SetTheme(usize),
}

/// A value easing towards its target.
#[derive(Debug, Clone, Copy, Default)]
struct Spring {
    value: f32,
    target: f32,
}

impl Spring {
    fn at(value: f32) -> Self {
        Self {
            value,
            target: value,
        }
    }

    /// Advance by `dt` seconds; returns whether it is still moving.
    fn step(&mut self, dt: f32, rate: f32) -> bool {
        self.value += (self.target - self.value) * (1.0 - (-rate * dt).exp());
        if (self.target - self.value).abs() < 0.002 {
            self.value = self.target;
        }
        self.value != self.target
    }
}

struct Row {
    plugin: PluginRow,
    knob: Spring,
    hover: Spring,
}

/// Title bar button plus the panel it opens.
pub struct Menu {
    rows: Vec<Row>,
    open: Spring,
    button_hover: Spring,
    themes: Vec<String>,
    theme: usize,
    /// Accent hue of each theme that has one.
    accents: Vec<Option<f32>>,
    ripple: Ripple,
}

impl Menu {
    pub fn new(plugins: Vec<PluginRow>) -> Self {
        let rows = plugins
            .into_iter()
            .map(|plugin| Row {
                knob: Spring::at(f32::from(u8::from(plugin.enabled))),
                hover: Spring::default(),
                plugin,
            })
            .collect();
        Self {
            rows,
            open: Spring::default(),
            button_hover: Spring::default(),
            themes: Vec::new(),
            theme: 0,
            accents: Vec::new(),
            ripple: Ripple::default(),
        }
    }

    /// Color the opening wave with each theme's own accent hue.
    pub fn with_accents(mut self, accents: Vec<Option<f32>>) -> Self {
        self.accents = accents;
        self
    }

    /// Offer `names` as themes, `selected` being the one in use.
    pub fn with_themes(mut self, names: Vec<String>, selected: usize) -> Self {
        self.themes = names;
        self.theme = selected;
        self
    }

    pub fn is_open(&self) -> bool {
        self.open.target > 0.5
    }

    /// Where the title bar button sits in a window `width` pixels wide.
    pub fn button_rect(&self, width: f32) -> Rect {
        Rect {
            x: (width - CAPTION_BUTTONS - BUTTON.w).max(0.0),
            ..BUTTON
        }
    }

    fn panel_rect(&self, width: f32) -> Rect {
        let button = self.button_rect(width);
        let x = (button.x + button.w - PANEL_WIDTH).max(8.0);
        let mut height = HEADER + ROW * self.rows.len().max(1) as f32 + PADDING;
        if !self.themes.is_empty() {
            let lines = self.themes.len().div_ceil(PER_LINE);
            height += THEME_LABEL + CHIP_LINE * lines as f32;
        }
        Rect::new(x, button.y + button.h + 8.0, PANEL_WIDTH, height)
    }

    fn row_rect(panel: Rect, index: usize) -> Rect {
        Rect::new(
            panel.x + 8.0,
            panel.y + HEADER + ROW * index as f32,
            panel.w - 16.0,
            ROW - 4.0,
        )
    }

    /// Where the theme section starts, below the plugin rows.
    fn themes_top(&self, panel: Rect) -> f32 {
        panel.y + HEADER + ROW * self.rows.len().max(1) as f32
    }

    /// Where the button of theme `index` is drawn.
    pub fn theme_rect(&self, width: f32, index: usize) -> Rect {
        self.chip_rect(self.panel_rect(width), index)
    }

    fn chip_rect(&self, panel: Rect, index: usize) -> Rect {
        let w = (panel.w - PADDING * 2.0) / PER_LINE as f32;
        Rect::new(
            panel.x + PADDING + w * (index % PER_LINE) as f32,
            self.themes_top(panel) + THEME_LABEL + CHIP_LINE * (index / PER_LINE) as f32,
            w - 8.0,
            CHIP_LINE - 8.0,
        )
    }

    /// Whether the menu owns this point, so Discord should not receive it.
    pub fn captures(&self, x: f32, y: f32, width: f32) -> bool {
        self.button_rect(width).contains(x, y)
            || (self.is_open() && self.panel_rect(width).contains(x, y))
    }

    pub fn pointer_moved(&mut self, x: f32, y: f32, width: f32) {
        let over_button = self.button_rect(width).contains(x, y);
        self.button_hover.target = f32::from(u8::from(over_button));
        let panel = self.panel_rect(width);
        let open = self.is_open();
        for (index, row) in self.rows.iter_mut().enumerate() {
            let over = open && Self::row_rect(panel, index).contains(x, y);
            row.hover.target = f32::from(u8::from(over));
        }
    }

    /// Handle a primary click. Clicking outside the open panel closes it.
    pub fn click(&mut self, x: f32, y: f32, width: f32) -> Option<MenuAction> {
        if self.button_rect(width).contains(x, y) {
            self.open.target = f32::from(u8::from(!self.is_open()));
            if self.is_open() {
                self.ripple.start();
            } else {
                self.ripple.stop();
            }
            return None;
        }
        if !self.is_open() {
            return None;
        }
        let panel = self.panel_rect(width);
        if !panel.contains(x, y) {
            self.open.target = 0.0;
            self.ripple.stop();
            return None;
        }
        let chip = (0..self.themes.len()).find(|i| self.chip_rect(panel, *i).contains(x, y));
        if let Some(index) = chip {
            self.theme = index;
            return Some(MenuAction::SetTheme(index));
        }
        let index = (0..self.rows.len()).find(|i| Self::row_rect(panel, *i).contains(x, y))?;
        let row = &mut self.rows[index];
        row.plugin.enabled = !row.plugin.enabled;
        row.knob.target = f32::from(u8::from(row.plugin.enabled));
        Some(MenuAction::SetEnabled {
            name: row.plugin.name.clone(),
            enabled: row.plugin.enabled,
        })
    }

    /// Advance animations; returns whether another frame is needed.
    pub fn tick(&mut self, dt: f32) -> bool {
        let mut moving = self.open.step(dt, 16.0);
        moving |= self.button_hover.step(dt, 20.0);
        for row in &mut self.rows {
            moving |= row.knob.step(dt, 18.0);
            moving |= row.hover.step(dt, 20.0);
        }
        moving |= self.ripple.step(dt);
        moving
    }

    /// Append the effects that lie beneath the button and the panel.
    pub fn paint_backdrop(&self, size: (f32, f32), out: &mut Vec<Quad>) {
        let button = self.button_rect(size.0);
        let origin = (button.x + button.w / 2.0, button.y + button.h / 2.0);
        let accent = self.accents.get(self.theme).copied().flatten();
        self.ripple
            .paint(origin, size, accent.unwrap_or(ACCENT.h), out);
    }

    /// Append this frame's quads, back to front.
    pub fn paint(&self, width: f32, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let button = self.button_rect(width);
        let lit = self.button_hover.value.max(self.open.value);
        out.push(Quad::fill(button, RAISED.mix(ACCENT, lit)).rounded(8.0));
        let label = "Dexcord";
        let label_x = button.x + (button.w - text.width(label, 14.0)) / 2.0;
        text.draw(label, (label_x, button.y + 18.0), 14.0, button.w, TEXT, out);

        let shown = self.open.value;
        if shown <= 0.0 {
            return;
        }
        // Slide down into place while fading in.
        let mut panel = self.panel_rect(width);
        panel.y -= (1.0 - shown) * 14.0;

        for layer in 1..=4 {
            let spread = layer as f32 * 4.0;
            let shadow = Rect::new(
                panel.x - spread,
                panel.y - spread + 6.0,
                panel.w + spread * 2.0,
                panel.h + spread * 2.0,
            );
            let color = Hsla::new(0.0, 0.0, 0.0, 0.10).fade(shown);
            out.push(Quad::fill(shadow, color).rounded(16.0 + spread));
        }
        out.push(
            Quad::fill(panel, SURFACE.fade(shown))
                .rounded(16.0)
                .bordered(1.0, OUTLINE.fade(shown)),
        );

        let left = panel.x + PADDING;
        let inner = panel.w - PADDING * 2.0;
        text.draw(
            "Dexcord",
            (left, panel.y + 30.0),
            20.0,
            inner,
            TEXT.fade(shown),
            out,
        );
        let enabled = self.rows.iter().filter(|r| r.plugin.enabled).count();
        let summary = format!("{enabled} / {} plugins enabled", self.rows.len());
        let dim = TEXT_DIM.fade(shown);
        text.draw(&summary, (left, panel.y + 50.0), 13.0, inner, dim, out);

        if self.rows.is_empty() {
            let y = panel.y + HEADER + 36.0;
            text.draw("No plugins installed", (left, y), 14.0, inner, dim, out);
        }
        for (index, row) in self.rows.iter().enumerate() {
            let area = Self::row_rect(panel, index);
            let hover = RAISED.fade(shown * row.hover.value);
            out.push(Quad::fill(area, hover).rounded(10.0));

            let text_width = area.w - 90.0;
            let name = TEXT.fade(shown);
            text.draw(
                &row.plugin.name,
                (left, area.y + 25.0),
                15.0,
                text_width,
                name,
                out,
            );
            let detail = &row.plugin.description;
            text.draw(detail, (left, area.y + 45.0), 12.0, text_width, dim, out);

            let track = Rect::new(area.x + area.w - 56.0, area.y + 19.0, 40.0, 22.0);
            let color = MUTED_TRACK.mix(ACCENT, row.knob.value).fade(shown);
            out.push(Quad::fill(track, color).rounded(11.0));
            let knob = Rect::new(
                track.x + 3.0 + 18.0 * row.knob.value,
                track.y + 3.0,
                16.0,
                16.0,
            );
            out.push(Quad::fill(knob, WHITE.fade(shown)).rounded(8.0));
        }

        if !self.themes.is_empty() {
            let y = self.themes_top(panel) + 18.0;
            text.draw("Theme", (left, y), 13.0, inner, dim, out);
        }
        for (index, name) in self.themes.iter().enumerate() {
            let chip = self.chip_rect(panel, index);
            let color = if index == self.theme { ACCENT } else { RAISED };
            out.push(Quad::fill(chip, color.fade(shown)).rounded(8.0));
            let x = chip.x + ((chip.w - text.width(name, 13.0)) / 2.0).max(6.0);
            let label = TEXT.fade(shown);
            text.draw(name, (x, chip.y + 18.0), 13.0, chip.w - 12.0, label, out);
        }
    }
}
