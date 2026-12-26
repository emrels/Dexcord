//! The Dexcord management menu: state, animation, layout and input.
//!
//! Pure logic in logical pixels; it knows nothing about how quads reach Discord.

use super::palette::{bounce, hue_between, BLURPLE};
use super::quad::Rect;
use super::settings_page::{Control, Setting, SettingValue};

/// Height of Discord's title bar, which stays usable while the menu is open.
pub const TITLE_BAR: f32 = 34.0;
pub(super) const PANEL_WIDTH: f32 = 480.0;
pub(super) const HEADER: f32 = 80.0;
pub(super) const ROW: f32 = 56.0;
pub(super) const PADDING: f32 = 26.0;
/// Theme swatches: their size, the step between two and between two lines.
const SWATCH: f32 = 22.0;
const SWATCH_STEP: f32 = 36.0;
const SWATCH_LINE: f32 = 34.0;
/// The tray they sit in: the gap above it, its height with one line of
/// swatches, and the room its label takes.
const TRAY_GAP: f32 = 10.0;
const TRAY: f32 = 44.0;
const TRAY_LABEL: f32 = 150.0;
const BOTTOM: f32 = 14.0;
const BUTTON: Rect = Rect::new(0.0, 4.0, 88.0, 26.0);
/// Room left for Discord's inbox, help and caption buttons, and for the same
/// gap before inbox as there is between it and help.
const CAPTION_BUTTONS: f32 = 204.0;
/// Seconds without input after which the light comes to rest, so that a menu
/// left open does not keep Discord redrawing.
pub const REST_AFTER: f32 = 12.0;
/// How much faster than written the opening plays: the wave, the edges and the
/// panel's arrival. The colors keep flowing at their own pace.
const PACE: f32 = 2.0;
/// How long the flash of a switched plugin lasts.
pub(super) const BURST: f32 = 0.5;
/// Seconds the menu takes to fold back into its button.
pub(super) const CLOSE: f32 = 0.62;
/// Opening time, in `age`, after which the panel stands where it rests.
pub(super) const LANDED: f32 = 0.9;
/// Seconds a settings page takes to slide in.
pub(super) const TURN: f32 = 0.22;
/// Seconds the colors take to bounce over to a newly chosen theme.
const CHANGE: f32 = 0.75;

/// A plugin as the menu shows it.
#[derive(Debug, Clone)]
pub struct PluginRow {
    pub name: String,
    pub description: String,
    pub enabled: bool,
    /// Settings the menu offers a page for; none without any.
    pub settings: Vec<Setting>,
}

/// Something the user asked for that the host has to carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    SetEnabled {
        name: String,
        enabled: bool,
    },
    SetSetting {
        plugin: String,
        key: String,
        value: SettingValue,
    },
    /// Index into the names given to [`Menu::with_themes`].
    SetTheme(usize),
    SetSound(bool),
}

/// A value easing towards its target.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Spring {
    pub value: f32,
    pub target: f32,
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

pub(super) struct Row {
    pub plugin: PluginRow,
    pub knob: Spring,
    pub hover: Spring,
    /// One per setting; only those of toggles are used.
    pub knobs: Vec<Spring>,
    /// Seconds since it was last switched.
    pub switched: f32,
}

/// Title bar button plus the panel it opens in the middle of the window.
pub struct Menu {
    pub(super) rows: Vec<Row>,
    pub(super) opened: bool,
    /// Seconds since closing began; [`CLOSE`] or more once it is over.
    pub(super) closing: f32,
    /// Seconds since the list or a settings page was turned to.
    pub(super) turned: f32,
    /// Seconds since a theme was chosen.
    pub(super) themed: f32,
    /// The accent hue its colors are changing from.
    pub(super) themed_from: Option<f32>,
    pub(super) button_hover: Spring,
    pub(super) themes: Vec<String>,
    pub(super) theme: usize,
    /// Accent hue of each theme that has one.
    pub(super) accents: Vec<Option<f32>>,
    pub(super) view: (f32, f32),
    /// The plugin whose settings show instead of the list.
    pub(super) page: Option<usize>,
    pub(super) pointer: (f32, f32),
    /// Opening time, which runs [`PACE`] times as fast as the clock.
    pub(super) age: f32,
    pub(super) flow: f32,
    idle: f32,
    pub(super) sound: bool,
    /// Whether Discord's title bar showed in the last frame.
    pub(super) title_bar: bool,
    /// Whether nothing of Discord's lay over the button in that frame.
    reachable: bool,
    /// The chime was asked for and not yet taken by the host.
    chime: bool,
}

impl Menu {
    pub fn new(plugins: Vec<PluginRow>) -> Self {
        let rows = plugins
            .into_iter()
            .map(|plugin| Row {
                knob: Spring::at(f32::from(u8::from(plugin.enabled))),
                hover: Spring::default(),
                switched: BURST,
                knobs: plugin.settings.iter().map(knob_of).collect(),
                plugin,
            })
            .collect();
        Self {
            rows,
            opened: false,
            closing: CLOSE,
            turned: TURN,
            themed: CHANGE,
            themed_from: None,
            button_hover: Spring::default(),
            themes: Vec::new(),
            theme: 0,
            accents: Vec::new(),
            view: (1280.0, 720.0),
            page: None,
            pointer: (-1.0, -1.0),
            age: 0.0,
            flow: 0.0,
            idle: 0.0,
            sound: true,
            chime: false,
            title_bar: true,
            reachable: true,
        }
    }

    /// Start with the opening chime on or off.
    pub fn with_sound(mut self, sound: bool) -> Self {
        self.sound = sound;
        self
    }

    /// Whether the last input asks for the chime; answers once.
    pub fn take_chime(&mut self) -> bool {
        std::mem::take(&mut self.chime)
    }

    /// Offer `names` as themes, `selected` being the one in use.
    pub fn with_themes(mut self, names: Vec<String>, selected: usize) -> Self {
        self.themes = names;
        self.theme = selected;
        self
    }

    /// Color the light with each theme's own accent hue.
    pub fn with_accents(mut self, accents: Vec<Option<f32>>) -> Self {
        self.accents = accents;
        self
    }

    /// Tell the menu the size of the window it is drawn in.
    pub fn set_viewport(&mut self, width: f32, height: f32) {
        self.view = (width, height);
    }

    /// Say whether Discord's title bar shows; without it there is no button.
    pub fn set_title_bar(&mut self, shown: bool) {
        self.title_bar = shown;
    }

    /// Say whether the button lies bare, or under something of Discord's.
    pub fn set_reachable(&mut self, reachable: bool) {
        self.reachable = reachable;
    }

    /// Whether this point is on the button, while a press would reach it.
    pub fn on_button(&self, x: f32, y: f32) -> bool {
        let bare = self.title_bar && self.reachable;
        (bare || self.is_open()) && self.button_rect().contains(x, y)
    }

    /// Whether nothing but the closed button is painted, which then belongs on
    /// the title bar's layer.
    pub fn is_only_a_button(&self) -> bool {
        !self.opened && self.closing >= CLOSE
    }

    /// Whether the menu is open, or opening. A closing one is not: it no
    /// longer takes input.
    pub fn is_open(&self) -> bool {
        self.opened
    }

    /// Whether a key message (its number and virtual key) stays with the menu.
    /// While open it takes every press; releases pass, so no key Discord saw
    /// go down stays held, and so does `Alt+F4`.
    pub fn takes_key(&self, message: u32, key: usize) -> bool {
        const KEY_DOWN: u32 = 0x100;
        const CHAR: u32 = 0x102;
        const DEAD_CHAR: u32 = 0x103;
        const SYSTEM_KEY_DOWN: u32 = 0x104;
        const SYSTEM_CHAR: u32 = 0x106;
        const F4: usize = 0x73;
        self.is_open()
            && match message {
                KEY_DOWN | CHAR | DEAD_CHAR | SYSTEM_CHAR => true,
                SYSTEM_KEY_DOWN => key != F4,
                _ => false,
            }
    }

    /// What `Esc` does: leave a settings page, or else close the menu.
    pub fn escape(&mut self) {
        self.idle = 0.0;
        if self.page.is_some() {
            self.turn_to(None);
        } else {
            self.close();
        }
    }

    pub(super) fn turn_to(&mut self, page: Option<usize>) {
        self.page = page;
        self.turned = 0.0;
    }

    pub fn close(&mut self) {
        if self.opened {
            self.opened = false;
            self.closing = 0.0;
        }
        self.idle = 0.0;
    }

    fn open(&mut self) {
        // Caught while closing, it turns back from about where it is.
        self.age = if self.closing < CLOSE {
            self.age.min(LANDED) * (1.0 - self.closing / CLOSE)
        } else {
            0.0
        };
        self.opened = true;
        self.closing = CLOSE;
        self.page = None;
        self.turned = TURN;
        self.chime = self.sound;
    }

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
        ((self.view.1 - TITLE_BAR - 12.0) / self.panel_height()).clamp(0.1, 1.0)
    }

    /// The pointer in the panel's terms.
    pub(super) fn panel_pointer(&self) -> (f32, f32) {
        let fit = self.fit();
        (self.pointer.0 / fit, self.pointer.1 / fit)
    }

    fn panel_height(&self) -> f32 {
        let mut height = HEADER + ROW * self.rows.len().max(1) as f32 + BOTTOM;
        if !self.themes.is_empty() {
            height += TRAY_GAP + self.tray_height(PANEL_WIDTH);
        }
        // One size for every page, so nothing moves under the pointer.
        height.max(HEADER + self.pages_height() + BOTTOM)
    }

    /// Where the open panel rests, in the middle of the window.
    pub fn panel_rect(&self) -> Rect {
        let fit = self.fit();
        let height = self.panel_height();
        let (wide, high) = (self.view.0 / fit, self.view.1 / fit);
        let width = PANEL_WIDTH.min(wide - 32.0);
        Rect::new(
            ((wide - width) / 2.0).round(),
            ((high - height) / 2.0).max((TITLE_BAR + 6.0) / fit).round(),
            width,
            height,
        )
    }

    pub(super) fn row_rect(panel: Rect, index: usize) -> Rect {
        Rect::new(
            panel.x + 14.0,
            panel.y + HEADER + ROW * index as f32,
            panel.w - 28.0,
            ROW - 4.0,
        )
    }

    /// Where the sound switch sits, in the top right corner of the panel.
    pub fn sound_rect(&self, panel: Rect) -> Rect {
        Rect::new(
            panel.x + panel.w - PADDING - 30.0,
            panel.y + 24.0,
            30.0,
            30.0,
        )
    }

    /// Where the theme swatches' tray sits, below the plugin rows.
    pub(super) fn tray_rect(&self, panel: Rect) -> Rect {
        Rect::new(
            panel.x + 14.0,
            panel.y + HEADER + ROW * self.rows.len().max(1) as f32 + TRAY_GAP,
            panel.w - 28.0,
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

    /// Whether the menu owns this point, so Discord should not receive it.
    /// While open it is modal below the title bar.
    pub fn captures(&self, x: f32, y: f32) -> bool {
        self.on_button(x, y) || (self.is_open() && y >= TITLE_BAR)
    }

    pub fn pointer_moved(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        self.idle = 0.0;
        let over_button = self.on_button(x, y);
        self.button_hover.target = f32::from(u8::from(over_button));
        let panel = self.panel_rect();
        let (x, y) = self.panel_pointer();
        let open = self.is_open() && self.page.is_none();
        for (index, row) in self.rows.iter_mut().enumerate() {
            let over = open && Self::row_rect(panel, index).contains(x, y);
            row.hover.target = f32::from(u8::from(over));
        }
    }

    /// Whether a press at this point does something, so the pointer shows it.
    pub fn clickable(&self, x: f32, y: f32) -> bool {
        if self.on_button(x, y) {
            return true;
        }
        if !self.is_open() {
            return false;
        }
        let panel = self.panel_rect();
        let (x, y) = (x / self.fit(), y / self.fit());
        if !panel.contains(x, y) {
            return false;
        }
        if self.sound_rect(panel).contains(x, y) {
            return true;
        }
        if let Some(plugin) = self.page {
            return self.clickable_on_page(plugin, x, y);
        }
        (0..self.themes.len()).any(|i| self.chip_rect(panel, i).contains(x, y))
            || (0..self.rows.len()).any(|i| Self::row_rect(panel, i).contains(x, y))
    }

    /// How far the change to a newly chosen theme is, while it goes on.
    pub fn theme_change(&self) -> Option<f32> {
        (self.themed < CHANGE).then_some(self.themed / CHANGE)
    }

    /// The accent hue showing now.
    fn shown_hue(&self) -> Option<f32> {
        let chosen = self.accents.get(self.theme).copied().flatten();
        match self.theme_change() {
            Some(done) => Some(hue_between(
                self.themed_from.unwrap_or(BLURPLE),
                chosen.unwrap_or(BLURPLE),
                bounce(done),
            )),
            None => chosen,
        }
    }

    /// Handle a primary click. Clicking outside the open panel closes it.
    pub fn click(&mut self, x: f32, y: f32) -> Option<MenuAction> {
        self.idle = 0.0;
        if self.on_button(x, y) {
            if self.is_open() {
                self.close();
            } else {
                self.open();
            }
            return None;
        }
        if !self.is_open() {
            return None;
        }
        let panel = self.panel_rect();
        let (x, y) = (x / self.fit(), y / self.fit());
        if !panel.contains(x, y) {
            self.close();
            return None;
        }
        if self.sound_rect(panel).contains(x, y) {
            self.sound = !self.sound;
            return Some(MenuAction::SetSound(self.sound));
        }
        if let Some(plugin) = self.page {
            return self.click_page(plugin, x, y);
        }
        let chip = (0..self.themes.len()).find(|i| self.chip_rect(panel, *i).contains(x, y));
        if let Some(index) = chip {
            if index != self.theme {
                self.themed_from = self.shown_hue();
                self.themed = 0.0;
                self.theme = index;
            }
            return Some(MenuAction::SetTheme(index));
        }
        let index = (0..self.rows.len()).find(|i| Self::row_rect(panel, *i).contains(x, y))?;
        if !self.rows[index].plugin.settings.is_empty() && self.options_rect(index).contains(x, y) {
            self.turn_to(Some(index));
            return None;
        }
        let row = &mut self.rows[index];
        row.plugin.enabled = !row.plugin.enabled;
        row.knob.target = f32::from(u8::from(row.plugin.enabled));
        row.switched = 0.0;
        Some(MenuAction::SetEnabled {
            name: row.plugin.name.clone(),
            enabled: row.plugin.enabled,
        })
    }

    /// Advance animations; returns whether another frame is needed.
    pub fn tick(&mut self, dt: f32) -> bool {
        let mut moving = self.button_hover.step(dt, 20.0);
        for row in &mut self.rows {
            moving |= row.knob.step(dt, 16.0);
            moving |= row.hover.step(dt, 18.0);
            for knob in &mut row.knobs {
                moving |= knob.step(dt, 16.0);
            }
            moving |= advance(&mut row.switched, dt, BURST);
        }
        moving |= advance(&mut self.turned, dt, TURN);
        moving |= advance(&mut self.themed, dt, CHANGE);
        // The frame that finishes closing puts the button back into the title
        // bar, so it still counts as moving.
        if !self.opened {
            moving |= advance(&mut self.closing, dt, CLOSE);
        }
        // The light flows for as long as somebody is there to see it.
        self.idle += dt;
        if self.opened && self.idle < REST_AFTER {
            self.age += dt * PACE;
            self.flow += dt;
            moving = true;
        }
        moving
    }
}

/// Run `clock` on towards `end`; returns whether it was still short of it.
fn advance(clock: &mut f32, dt: f32, end: f32) -> bool {
    let running = *clock < end;
    *clock = (*clock + dt).min(end);
    running
}

fn swatches_per_line(panel_width: f32) -> usize {
    let room = panel_width - PADDING * 2.0 - TRAY_LABEL + SWATCH_STEP - SWATCH;
    ((room / SWATCH_STEP) as usize).max(1)
}

fn knob_of(setting: &Setting) -> Spring {
    let on = matches!(setting.control, Control::Toggle(true));
    Spring::at(f32::from(u8::from(on)))
}
