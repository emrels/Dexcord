//! Management menu behavior, its look and the primitive encoding.

use dexnative::ui::menu::{Menu, MenuAction, PluginRow, TITLE_BAR};
use dexnative::ui::palette::Palette;
use dexnative::ui::preferences_page::Preference;
use dexnative::ui::quad::{Hsla, Quad, Rect};
use dexnative::ui::sections::Section;
use dexnative::ui::settings_page::{Control, Setting};
use dexnative::ui::text::TextPainter;

pub(crate) const WIDTH: f32 = 1920.0;
pub(crate) const HEIGHT: f32 = 1080.0;

pub(crate) fn plugin(name: &str, description: &str, enabled: bool) -> PluginRow {
    PluginRow {
        name: name.into(),
        description: description.into(),
        enabled,
        settings: Vec::new(),
        locked: false,
        access: None,
        details: Default::default(),
    }
}

pub(crate) fn menu_of(rows: Vec<PluginRow>) -> Menu {
    let mut menu = Menu::new(rows);
    menu.set_viewport(WIDTH, HEIGHT);
    menu
}

pub(crate) fn menu() -> Menu {
    menu_of(vec![plugin("logger", "Logs metadata", true)])
}

pub(crate) fn run(menu: &mut Menu, seconds: f32) -> bool {
    let mut moving = false;
    for _ in 0..(seconds * 60.0) as usize {
        moving = menu.tick(1.0 / 60.0);
    }
    moving
}

pub(crate) fn painter() -> TextPainter {
    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf").unwrap();
    let icons = std::fs::read(r"C:\Windows\Fonts\segmdl2.ttf").unwrap();
    TextPainter::new(&font).unwrap().with_icons(&icons).unwrap()
}

pub(crate) fn paint(menu: &Menu, text: &mut TextPainter) -> Vec<Quad> {
    let mut quads = Vec::new();
    menu.paint(text, &mut quads);
    quads
}

/// Open the menu on its three tiles.
pub(crate) fn open_home(menu: &mut Menu) {
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    run(menu, 2.0);
}

/// Open the menu and the part behind the tile of `section`.
pub(crate) fn open_at(menu: &mut Menu, section: Section) {
    open_home(menu);
    let (x, y) = middle(menu, menu.tile_rect(section));
    menu.click(x, y);
    run(menu, 2.0);
}

/// Open the menu on the plugins.
pub(crate) fn open(menu: &mut Menu) {
    open_at(menu, Section::Plugins);
}

/// The middle of part of the panel, where a window too low shrinks it.
fn middle(menu: &Menu, area: Rect) -> (f32, f32) {
    let fit = menu.fit();
    ((area.x + area.w / 2.0) * fit, (area.y + area.h / 2.0) * fit)
}

#[test]
fn closed_menu_only_captures_its_button() {
    let menu = menu();
    let button = menu.button_rect();

    assert!(menu.captures(button.x + 1.0, button.y + 1.0));
    assert!(!menu.captures(button.x, button.y + 120.0));
}

#[test]
fn open_menu_is_modal_below_the_title_bar() {
    let mut menu = menu();
    open(&mut menu);

    assert!(menu.captures(10.0, 900.0));
    assert!(!menu.captures(10.0, TITLE_BAR - 1.0));
}

#[test]
fn clicking_a_row_toggles_the_plugin() {
    let mut menu = menu();
    open(&mut menu);
    let panel = menu.panel_rect();

    let action = menu.click(panel.x + 40.0, panel.y + 90.0);

    assert_eq!(
        action,
        Some(MenuAction::SetEnabled {
            name: "logger".into(),
            enabled: false
        })
    );
}

#[test]
fn a_locked_switch_that_asks_for_nothing_does_nothing() {
    let mut locked = plugin("logger", "Off", false);
    locked.locked = true;
    let mut menu = menu_of(vec![locked]);
    open(&mut menu);
    let panel = menu.panel_rect();

    assert_eq!(menu.click(panel.x + 40.0, panel.y + 90.0), None);
}

#[test]
fn clicking_outside_closes_the_panel() {
    let mut menu = menu();
    open(&mut menu);

    assert_eq!(menu.click(10.0, 900.0), None);
    assert!(!menu.is_open());
}

#[test]
fn closing_ends_the_animation_and_leaves_only_the_button() {
    let mut menu = menu();
    let mut text = painter();
    let closed = paint(&menu, &mut text).len();
    open(&mut menu);
    assert!(paint(&menu, &mut text).len() > closed + 100);

    menu.close();
    assert!(!run(&mut menu, 2.0));

    assert_eq!(paint(&menu, &mut text).len(), closed);
}

#[test]
fn the_open_menu_shows_three_tiles_side_by_side() {
    let mut menu = menu();
    open_home(&mut menu);
    let (panel, tiles) = (menu.panel_rect(), Section::ALL.map(|s| menu.tile_rect(s)));

    assert_eq!(menu.section(), None);
    for pair in tiles.windows(2) {
        assert_eq!(pair[0].y, pair[1].y);
        assert!(pair[0].x + pair[0].w < pair[1].x);
    }
    assert!(tiles
        .iter()
        .all(|t| panel.contains(t.x, t.y) && panel.contains(t.x + t.w - 1.0, t.y + t.h - 1.0)));
}

#[test]
fn a_tile_becomes_a_bar_across_all_three_with_its_part_under_it() {
    let mut menu = menu_of(vec![plugin("one", "", true), plugin("two", "", true)]);
    open_home(&mut menu);
    let home = menu.panel_rect();
    let (first, last) = (
        menu.tile_rect(Section::Plugins),
        menu.tile_rect(Section::Settings),
    );

    let (x, y) = middle(&menu, menu.tile_rect(Section::Themes));
    menu.click(x, y);
    assert_eq!(menu.section(), Some(Section::Themes));

    let bar = menu.bar_rect();
    assert_eq!((bar.x, bar.x + bar.w), (first.x, last.x + last.w));

    // The panel stretches down to what is under the bar, not at once.
    let (x, y) = middle(&menu, bar);
    menu.click(x, y);
    run(&mut menu, 2.0);
    let (x, y) = middle(&menu, menu.tile_rect(Section::Plugins));
    menu.click(x, y);
    menu.tick(1.0 / 60.0);
    let full = menu.panel_rect();
    assert!(menu.shape().1.h < full.h);
    assert!(!run(&mut menu, 2.0));
    assert_eq!(menu.shape().1, full);
    assert!(full.h > home.h);
}

#[test]
fn the_bar_and_escape_go_one_level_up() {
    let mut menu = menu();
    open(&mut menu);

    let (x, y) = middle(&menu, menu.bar_rect());
    menu.click(x, y);
    assert_eq!(menu.section(), None);
    assert!(menu.is_open());

    let (x, y) = middle(&menu, menu.tile_rect(Section::Settings));
    menu.click(x, y);
    menu.escape();
    assert_eq!(menu.section(), None);
    menu.escape();
    assert!(!menu.is_open());
}

#[test]
fn the_menu_opens_on_its_tiles_again() {
    let mut menu = menu();
    open(&mut menu);
    menu.close();
    run(&mut menu, 2.0);

    open_home(&mut menu);

    assert_eq!(menu.section(), None);
    assert_eq!(menu.shape().1, menu.panel_rect());
}

#[test]
fn a_card_chooses_its_theme() {
    let names = ["Default", "Midnight", "Forest", "Rose", "Amber"];
    let mut menu = menu().with_themes(names.map(String::from).to_vec(), 0);
    open_at(&mut menu, Section::Themes);
    let panel = menu.panel_rect();

    let last = menu.theme_rect(4);
    assert!(panel.contains(last.x + last.w - 1.0, last.y + last.h - 1.0));
    let (x, y) = middle(&menu, last);
    assert_eq!(menu.click(x, y), Some(MenuAction::SetTheme(4)));
    assert_eq!(menu.click(x, y), None);
}

#[test]
fn a_setting_of_dexcord_is_switched_in_the_settings() {
    let preference = Preference {
        key: "block_crash_reports".into(),
        label: "Block crash reports".into(),
        note: String::new(),
        on: true,
    };
    let versions = vec![("Dexcord".into(), "1.0".into())];
    let mut menu = menu().with_preferences(vec![preference], versions);
    open_at(&mut menu, Section::Settings);

    let (x, y) = middle(&menu, menu.preference_rect(0));
    assert!(menu.clickable(x, y));
    let switched = |on| {
        Some(MenuAction::SetPreference {
            key: "block_crash_reports".into(),
            on,
        })
    };
    assert_eq!(menu.click(x, y), switched(false));
    assert_eq!(menu.click(x, y), switched(true));

    // One the host could not save goes back.
    let off = menu.click(x, y).unwrap();
    menu.undo(&off);
    assert_eq!(menu.click(x, y), switched(false));
}

#[test]
fn a_press_on_what_is_still_folding_up_leaves_the_menu_open() {
    let mut menu = menu_of(vec![plugin("one", "", true), plugin("two", "", true)]);
    open(&mut menu);
    let open_at = menu.panel_rect();
    let (x, y) = middle(&menu, menu.bar_rect());
    menu.click(x, y);
    menu.tick(1.0 / 60.0);

    let (x, y) = (open_at.x + 20.0, open_at.y + open_at.h - 10.0);
    assert!(!menu.panel_rect().contains(x, y) && menu.shape().1.contains(x, y));
    assert_eq!(menu.click(x, y), None);
    assert!(menu.is_open());
}

#[test]
fn the_menu_itself_has_no_glows_or_gradients() {
    let mut menu = menu().with_themes(vec!["Default".into(), "Forest".into()], 0);
    let mut text = painter();
    open(&mut menu);
    let panel = menu.panel_rect();
    menu.pointer_moved(panel.x + 60.0, panel.y + 90.0);
    run(&mut menu, 0.5);

    // The frame and everything inside it; the dark shadow around is as wide
    // as the panel and is left out. Nothing dims the window around.
    let fancy: Vec<Quad> = paint(&menu, &mut text)
        .into_iter()
        .filter(|q| q.gradient.is_some() || (q.blur.is_some() && q.bounds.w < panel.w))
        .filter(|q| q.bounds.w < panel.w + 8.0)
        .filter(|q| panel.contains(q.bounds.x + 4.0, q.bounds.y + 4.0))
        .collect();

    assert!(fancy.is_empty(), "{fancy:?}");
    let dim = paint(&menu, &mut text);
    assert!(dim.iter().all(|q| q.bounds.w < WIDTH));
}

#[test]
fn the_menu_is_drawn_without_a_hue_but_for_its_switches() {
    let mut menu = menu_of(vec![plugin("logger", "Off", false)]);
    let mut text = painter();
    open(&mut menu);

    let colored: Vec<Quad> = paint(&menu, &mut text)
        .into_iter()
        .filter(|q| q.background.a > 0.0 && q.background.s > 0.0 && q.background.l < 0.9)
        .collect();

    assert!(colored.is_empty(), "{colored:?}");
}

#[test]
fn quad_is_encoded_at_the_offsets_gpui_reads() {
    let quad = Quad::fill(Rect::new(1.0, 2.0, 3.0, 4.0), Hsla::new(0.1, 0.2, 0.3, 0.4))
        .rounded(5.0)
        .bordered(6.0, Hsla::new(0.5, 0.6, 0.7, 0.8));

    let bytes = quad.to_primitive(Rect::new(0.0, 0.0, 9.0, 9.0)).0;
    let at = |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());

    assert_eq!(bytes[0], 3);
    assert_eq!([at(0x10), at(0x1c), at(0x28)], [1.0, 4.0, 9.0]);
    assert_eq!([at(0x38), at(0x44)], [0.1, 0.4]);
    assert_eq!([at(0x78), at(0x88), at(0xa4)], [0.5, 5.0, 6.0]);
}

#[test]
fn gradient_and_glow_use_their_own_layouts() {
    let area = Rect::new(1.0, 2.0, 3.0, 4.0);
    let (red, blue) = (Hsla::new(0.0, 1.0, 0.5, 1.0), Hsla::new(0.6, 1.0, 0.5, 1.0));
    let mask = Rect::new(0.0, 0.0, 9.0, 9.0);

    let gradient = Quad::fill(area, red).gradient(90.0, red, blue);
    let bytes = gradient.to_primitive(mask).0;
    let at = |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    assert_eq!([bytes[0], bytes[0x30]], [3, 1]);
    assert_eq!([at(0x48), at(0x60), at(0x70)], [90.0, 0.6, 1.0]);

    let glow = Quad::glow(area, blue, 7.0).clipped(area);
    let bytes = glow.to_primitive(mask).0;
    let at = |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    assert_eq!(bytes[0], 2);
    // Painted area three radii larger than the shape.
    assert_eq!([at(0x0c), at(0x10), at(0x30)], [7.0, -20.0, 1.0]);
    assert_eq!([at(0x40), at(0x50), at(0x70)], [0.6, 1.0, 0.0]);
}

#[test]
fn palette_loops_and_follows_an_accent() {
    let spectrum = Palette::default();
    assert_eq!(spectrum.at(0.25, 1.0), spectrum.at(1.25, 1.0));

    let green = Palette {
        accent: Some(0.4),
        ..Palette::default()
    };
    for step in 0..10 {
        let color = green.at(step as f32 / 10.0, 1.0);
        assert!((color.h - 0.4).abs() <= 0.1, "{color:?}");
    }
}

/// Writes a timeline of the menu as primitives, 50 frames a second: the button
/// pointed at and pressed, a plugin switched, another theme, a settings page
/// and closing. `dev/tools/preview.py` turns it into an animation.
#[test]
#[ignore = "manual preview helper"]
fn dump_menu_frames() {
    let mut settings = plugin(
        "dexcord-no-analytics",
        "Empties Discord's analytics and metrics uploads",
        true,
    );
    settings.settings = [
        ("science", "Block usage analytics"),
        ("metrics", "Block performance metrics"),
    ]
    .map(|(key, label)| Setting {
        key: key.into(),
        label: label.into(),
        control: Control::Toggle(true),
    })
    .into();
    let mut editor = plugin(
        "dexcord-message-editor",
        "Replaces text in the messages you send",
        false,
    );
    editor.settings = vec![Setting {
        key: "rules".into(),
        label: "Replacements".into(),
        control: Control::Fixed(":shrug:".into()),
    }];
    let mut logger = plugin("dexcord-logger", "Logs gateway events for debugging", true);
    logger.settings = vec![Setting {
        key: "direction".into(),
        label: "Frames to log".into(),
        control: Control::Choice {
            options: ["both", "c2s", "s2c"].map(String::from).to_vec(),
            selected: 0,
        },
    }];
    let names = ["Default", "Midnight", "Forest", "Rose", "Amber"];
    let menu = menu_of(vec![
        plugin(
            "dexcord-keep-deleted",
            "Deleted messages stay on screen, marked in red",
            true,
        ),
        editor,
        logger,
        settings,
    ])
    .with_themes(names.map(String::from).to_vec(), 0)
    .with_accents(vec![None, Some(0.58), Some(0.40), Some(0.93), Some(0.08)]);
    let preference = |key: &str, label: &str, note: &str, on| Preference {
        key: key.into(),
        label: label.into(),
        note: note.into(),
        on,
    };
    let mut menu = menu.with_preferences(
        vec![
            preference(
                "block_crash_reports",
                "Block crash reports",
                "They tell Discord it was modified",
                true,
            ),
            preference(
                "check_updates",
                "Check plugin updates",
                "Asks GitHub; the log names newer ones",
                false,
            ),
        ],
        vec![
            ("Dexcord".into(), "0.1.0".into()),
            ("Discord".into(), "2.0.102170".into()),
        ],
    );
    let size = std::env::var("DEXCORD_MENU_SIZE").unwrap();
    let (w, h) = size.split_once('x').unwrap();
    let (w, h): (f32, f32) = (w.parse().unwrap(), h.parse().unwrap());
    menu.set_viewport(w, h);
    let mut text = painter();

    let mut bytes = Vec::new();
    // `r,g,b` of Discord's title bar, to see the menu in its colors.
    if let Ok(ground) = std::env::var("DEXCORD_MENU_GROUND") {
        let mut part = ground.split(',').map(|v| v.parse::<f32>().unwrap() / 255.0);
        let mut next = || part.next().unwrap();
        menu.set_ground(dexnative::ui::quad::Hsla::from_rgb(next(), next(), next()));
    }
    for frame in 0..500u32 {
        let fit = menu.fit();
        let panel = menu.panel_rect();
        let row = |index: f32| {
            (
                (panel.x + 150.0) * fit,
                (panel.y + 86.0 + 56.0 * index) * fit,
            )
        };
        let press = |menu: &mut Menu, (x, y): (f32, f32)| {
            menu.pointer_moved(x, y);
            menu.click(x, y);
        };
        let point = |menu: &mut Menu, (x, y): (f32, f32)| menu.pointer_moved(x, y);
        let tile = |menu: &Menu, section| middle(menu, menu.tile_rect(section));
        match frame {
            12 => {
                let at = middle_of_button(&menu);
                point(&mut menu, at);
            }
            30 | 460 => {
                let at = middle_of_button(&menu);
                press(&mut menu, at);
            }
            60 => {
                let at = tile(&menu, Section::Plugins);
                point(&mut menu, at);
            }
            80 => {
                let at = tile(&menu, Section::Plugins);
                press(&mut menu, at);
            }
            120 => point(&mut menu, row(1.0)),
            135 => press(&mut menu, row(1.0)),
            165 => {
                let at = middle(&menu, menu.options_rect(3));
                press(&mut menu, at);
            }
            200 => {
                let at = middle(&menu, menu.back_rect());
                press(&mut menu, at);
            }
            230 | 325 => {
                let at = middle(&menu, menu.bar_rect());
                press(&mut menu, at);
            }
            260 => {
                let at = tile(&menu, Section::Themes);
                press(&mut menu, at);
            }
            295 => {
                let at = middle(&menu, menu.theme_rect(3));
                press(&mut menu, at);
            }
            355 => {
                let at = tile(&menu, Section::Settings);
                press(&mut menu, at);
            }
            400 => {
                let at = middle(&menu, menu.preference_rect(1));
                press(&mut menu, at);
            }
            _ => {}
        }
        menu.tick(1.0 / 50.0);
        let quads = paint(&menu, &mut text);
        bytes.extend((quads.len() as u32).to_le_bytes());
        for quad in quads {
            bytes.extend(quad.to_primitive(Rect::new(0.0, 0.0, w, h)).0);
        }
    }
    std::fs::write(std::env::var("DEXCORD_MENU_DUMP").unwrap(), bytes).unwrap();
}

fn middle_of_button(menu: &Menu) -> (f32, f32) {
    let button = menu.button_rect();
    (button.x + button.w / 2.0, button.y + button.h / 2.0)
}

#[test]
fn the_open_menu_keeps_key_presses_from_discord() {
    let mut menu = Menu::new(Vec::new());
    menu.set_viewport(1920.0, 1080.0);
    assert!(!menu.takes_key(0x100, 0x41), "closed menu took a key");

    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);

    for (message, key) in [(0x100, 0x41), (0x100, 0x0d), (0x102, 0x61), (0x104, 0x12)] {
        assert!(menu.takes_key(message, key), "{message:#x} {key:#x} leaked");
    }
    // Releases and Alt+F4 still reach Discord.
    for (message, key) in [(0x101, 0x41), (0x105, 0x12), (0x104, 0x73)] {
        assert!(!menu.takes_key(message, key), "{message:#x} {key:#x} held");
    }
}

#[test]
fn only_what_reacts_to_a_press_is_clickable() {
    let mut menu = menu();
    let button = menu.button_rect();
    assert!(menu.clickable(button.x + 1.0, button.y + 1.0));
    assert!(!menu.clickable(10.0, 500.0));

    open(&mut menu);
    let panel = menu.panel_rect();
    assert!(menu.clickable(panel.x + 60.0, panel.y + 90.0));
    // Outside the panel a press only closes the menu.
    assert!(!menu.clickable(10.0, 500.0));
}
