//! The Dexcord management menu: state and the clocks of what moves in it.
//!
//! Pure logic in logical pixels; it knows nothing about how quads reach Discord.

mod input;

use super::about_page::Details;
use super::consent::{Consent, ConsentRequest};
use super::palette::{bounce, hue_between, BLURPLE};
use super::preferences_page::Choice;
use super::quad::Hsla;
use super::sections::{Section, ENTERED};
use super::settings_page::{Control, Setting, SettingValue};
use super::style::SURFACE;
use super::tones::Tones;
use super::unfold::Bounce;

/// Height of Discord's title bar, which stays usable while the menu is open.
pub const TITLE_BAR: f32 = 34.0;
/// How long the flash of a switched plugin lasts.
pub(super) const BURST: f32 = 0.5;
/// Seconds a settings page takes to slide in.
pub(super) const TURN: f32 = 0.22;
/// Seconds the colors take to bounce over to a newly chosen theme.
const CHANGE: f32 = 0.75;

/// A plugin as the menu shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginRow {
    pub name: String,
    pub description: String,
    pub enabled: bool,
    /// Its switch does nothing: the user has not accepted what it asks for.
    pub locked: bool,
    /// Settings the menu offers a page for; none without any.
    pub settings: Vec<Setting>,
    /// What it asks to be allowed, `on` where an optional one is held; `None`
    /// for a plugin that asks for nothing.
    pub access: Option<ConsentRequest>,
    /// What the page about it says; none without anything to say.
    pub details: Details,
}

impl PluginRow {
    /// Whether it has a page of its own to open.
    pub(super) fn has_page(&self) -> bool {
        !self.settings.is_empty() || self.access.is_some() || !self.details.is_empty()
    }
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
    /// Allow a plugin these of what its question showed, and switch it on.
    Allow {
        plugin: String,
        granted: Vec<String>,
    },
    /// The question was answered with no.
    Refuse {
        plugin: String,
    },
    /// An optional permission was switched on the plugin's page.
    SetPermission {
        plugin: String,
        permission: String,
        held: bool,
    },
    /// Take back everything the plugin was allowed.
    Revoke {
        plugin: String,
    },
    /// One of Dexcord's own settings was switched.
    SetPreference {
        key: String,
        on: bool,
    },
}

/// A value easing towards its target.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Spring {
    pub value: f32,
    pub target: f32,
}

impl Spring {
    pub(super) fn at(value: f32) -> Self {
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

/// The title bar button, which grows into the panel.
pub struct Menu {
    pub(super) rows: Vec<Row>,
    /// The questions plugins' permissions wait on.
    pub(super) consent: Consent,
    pub(super) opened: bool,
    /// How far the button has grown into the panel, each way: `0` closed, `1`
    /// open.
    pub(super) wide: Bounce,
    pub(super) tall: Bounce,
    /// The part that is open; none while the three tiles show.
    pub(super) section: Option<Section>,
    /// The part that is open, or was last: it still shows while it folds up.
    pub(super) shown: Section,
    /// How far its tile has become the bar across the top.
    pub(super) morph: Bounce,
    /// How high the panel is on its way to the height of what shows.
    pub(super) deep: Bounce,
    /// Seconds what is under the bar has had to arrive.
    pub(super) entered: f32,
    pub(super) tile_hover: [Spring; 3],
    /// Dexcord's own settings, and what runs in which version.
    pub(super) preferences: Vec<Choice>,
    pub(super) versions: Vec<(String, String)>,
    /// Seconds the contents have had to arrive.
    pub(super) age: f32,
    /// What the menu is drawn in, from Discord's color under its button.
    pub(super) tones: Tones,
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
    /// Whether the page about that plugin shows instead of its settings.
    pub(super) about: bool,
    /// Whether the list of who holds which permission shows instead.
    pub(super) overview: bool,
    pub(super) pointer: (f32, f32),
    /// Something that shows may have changed since the last frame.
    stale: bool,
    /// Whether Discord's title bar showed in the last frame.
    pub(super) title_bar: bool,
    /// Whether nothing of Discord's lay over the button in that frame.
    reachable: bool,
}

impl Menu {
    pub fn new(plugins: Vec<PluginRow>) -> Self {
        Self {
            rows: plugins.into_iter().map(row_of).collect(),
            consent: Consent::default(),
            opened: false,
            wide: Bounce::default(),
            tall: Bounce::default(),
            section: None,
            shown: Section::default(),
            morph: Bounce::default(),
            deep: Bounce::default(),
            entered: ENTERED,
            tile_hover: [Spring::default(); 3],
            preferences: Vec::new(),
            versions: Vec::new(),
            age: 0.0,
            tones: Tones::on(SURFACE),
            turned: TURN,
            themed: CHANGE,
            themed_from: None,
            button_hover: Spring::default(),
            themes: Vec::new(),
            theme: 0,
            accents: Vec::new(),
            view: (1280.0, 720.0),
            page: None,
            about: false,
            overview: false,
            pointer: (-1.0, -1.0),
            stale: false,
            title_bar: true,
            reachable: true,
        }
    }

    /// Show `plugins` in place of the rows there were, as when one is
    /// installed while Discord runs.
    pub fn set_rows(&mut self, plugins: Vec<PluginRow>) {
        let shown = self.page.and_then(|at| self.rows.get(at));
        let shown = shown.map(|row| row.plugin.name.clone());
        let mut old = std::mem::take(&mut self.rows);
        self.rows = plugins
            .into_iter()
            .map(
                |plugin| match old.iter().position(|r| r.plugin.name == plugin.name) {
                    Some(at) => {
                        let mut row = old.swap_remove(at);
                        row.knob.target = f32::from(u8::from(plugin.enabled));
                        row.knobs = plugin.settings.iter().map(knob_of).collect();
                        row.plugin = plugin;
                        row
                    }
                    None => row_of(plugin),
                },
            )
            .collect();
        self.page = shown.and_then(|name| self.rows.iter().position(|r| r.plugin.name == name));
        self.about &= self.page.is_some();
        let rows = &self.rows;
        self.consent
            .keep_review_of(|name| rows.iter().any(|r| r.plugin.name == name));
    }

    /// Ask the user about these plugins' permissions, the first now.
    pub fn ask(&mut self, requests: Vec<ConsentRequest>) {
        self.consent.ask(requests);
        self.stale = true;
    }

    /// The questions waiting, for the host and tests to look at.
    pub fn consent(&self) -> &Consent {
        &self.consent
    }

    /// Whether the menu or a question holds everything below the title bar.
    pub fn is_modal(&self) -> bool {
        self.is_open() || self.consent.asking().is_some()
    }

    /// Offer `names` as themes, `selected` being the one in use.
    pub fn with_themes(mut self, names: Vec<String>, selected: usize) -> Self {
        self.themes = names;
        self.theme = selected;
        self
    }

    /// Color the switches with each theme's own accent hue.
    pub fn with_accents(mut self, accents: Vec<Option<f32>>) -> Self {
        self.accents = accents;
        self
    }

    /// Draw in the colors that go with `ground`, Discord's color under the
    /// button.
    pub fn set_ground(&mut self, ground: Hsla) {
        let tones = Tones::on(ground);
        self.stale |= tones != self.tones;
        self.tones = tones;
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
        !self.showing() && self.consent.asking().is_none()
    }

    /// Whether the menu is open, or opening. A closing one is not: it no
    /// longer takes input.
    pub fn is_open(&self) -> bool {
        self.opened
    }

    pub(super) fn turn_to(&mut self, page: Option<usize>) {
        self.page = page;
        self.about = false;
        self.overview = false;
        self.turned = 0.0;
    }

    pub(super) fn turn_to_holders(&mut self) {
        self.turn_to(None);
        self.overview = true;
    }

    pub fn close(&mut self) {
        self.opened = false;
        self.stale = true;
    }

    fn open(&mut self) {
        // Caught while closing, an open part folds back up into its tile.
        let caught = self.showing();
        self.opened = true;
        self.section = None;
        self.page = None;
        self.about = false;
        self.overview = false;
        self.turned = TURN;
        if !caught {
            self.morph = Bounce::at(0.0);
            self.deep = Bounce::at(self.panel_height());
        }
        self.stale = true;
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

    /// Advance animations; returns whether another frame is needed.
    pub fn tick(&mut self, dt: f32) -> bool {
        let mut moving = self.button_hover.step(dt, 20.0);
        for tile in &mut self.tile_hover {
            moving |= tile.step(dt, 18.0);
        }
        for choice in &mut self.preferences {
            moving |= choice.knob.step(dt, 16.0);
        }
        moving |= advance(&mut self.entered, dt, ENTERED);
        for row in &mut self.rows {
            moving |= row.knob.step(dt, 16.0);
            moving |= row.hover.step(dt, 18.0);
            for knob in &mut row.knobs {
                moving |= knob.step(dt, 16.0);
            }
            moving |= advance(&mut row.switched, dt, BURST);
        }
        moving |= advance(&mut self.turned, dt, TURN);
        moving |= self.consent.tick(dt);
        moving |= advance(&mut self.themed, dt, CHANGE);
        // The frame that finishes closing puts the button back into the title
        // bar, so it still counts as moving.
        moving |= self.unfold(dt);
        moving | std::mem::take(&mut self.stale)
    }
}

/// Run `clock` on towards `end`; returns whether it was still short of it.
fn advance(clock: &mut f32, dt: f32, end: f32) -> bool {
    let running = *clock < end;
    *clock = (*clock + dt).min(end);
    running
}

/// A row at rest.
fn row_of(plugin: PluginRow) -> Row {
    Row {
        knob: Spring::at(f32::from(u8::from(plugin.enabled))),
        hover: Spring::default(),
        switched: BURST,
        knobs: plugin.settings.iter().map(knob_of).collect(),
        plugin,
    }
}

fn knob_of(setting: &Setting) -> Spring {
    let on = matches!(setting.control, Control::Toggle(true));
    Spring::at(f32::from(u8::from(on)))
}
