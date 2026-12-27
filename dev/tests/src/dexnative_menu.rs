//! Management menu behavior, its light and the primitive encoding.

use dexnative::ui::aura::Aura;
use dexnative::ui::menu::{Menu, MenuAction, PluginRow, REST_AFTER, TITLE_BAR};
use dexnative::ui::palette::Palette;
use dexnative::ui::quad::{Hsla, Quad, Rect};
use dexnative::ui::settings_page::{Control, Setting};
use dexnative::ui::text::TextPainter;

const WIDTH: f32 = 1920.0;
const HEIGHT: f32 = 1080.0;

fn plugin(name: &str, description: &str, enabled: bool) -> PluginRow {
    PluginRow {
        name: name.into(),
        description: description.into(),
        enabled,
        settings: Vec::new(),
    }
}

fn menu_of(rows: Vec<PluginRow>) -> Menu {
    let mut menu = Menu::new(rows);
    menu.set_viewport(WIDTH, HEIGHT);
    menu
}

fn menu() -> Menu {
    menu_of(vec![plugin("logger", "Logs metadata", true)])
}

fn run(menu: &mut Menu, seconds: f32) -> bool {
    let mut moving = false;
    for _ in 0..(seconds * 60.0) as usize {
        moving = menu.tick(1.0 / 60.0);
    }
    moving
}

fn painter() -> TextPainter {
    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf").unwrap();
    TextPainter::new(&font).unwrap()
}

fn paint(menu: &Menu, text: &mut TextPainter) -> Vec<Quad> {
    let mut quads = Vec::new();
    menu.paint(text, &mut quads);
    quads
}

fn open(menu: &mut Menu) {
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    run(menu, 2.0);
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
fn panel_is_centered() {
    let panel = menu().panel_rect();

    assert!((panel.x + panel.w / 2.0 - WIDTH / 2.0).abs() <= 1.0);
    assert!((panel.y + panel.h / 2.0 - HEIGHT / 2.0).abs() <= 1.0);
}

#[test]
fn clicking_a_row_toggles_the_plugin() {
    let mut menu = menu();
    open(&mut menu);
    let panel = menu.panel_rect();

    let action = menu.click(panel.x + 40.0, panel.y + 130.0);

    assert_eq!(
        action,
        Some(MenuAction::SetEnabled {
            name: "logger".into(),
            enabled: false
        })
    );
}

#[test]
fn clicking_outside_closes_the_panel() {
    let mut menu = menu();
    open(&mut menu);

    assert_eq!(menu.click(10.0, 900.0), None);
    assert!(!menu.is_open());
}

#[test]
fn the_light_flows_while_in_use_then_rests() {
    let mut menu = menu();
    open(&mut menu);
    assert!(run(&mut menu, 1.0));

    assert!(!run(&mut menu, REST_AFTER));

    menu.pointer_moved(10.0, 500.0);
    assert!(menu.tick(0.0));
}

#[test]
fn closing_ends_the_animation_and_leaves_only_the_button() {
    let mut menu = menu();
    let mut text = painter();
    let closed = paint(&menu, &mut text).len();
    open(&mut menu);
    assert!(paint(&menu, &mut text).len() > closed + 200);

    menu.close();
    assert!(!run(&mut menu, 2.0));

    assert_eq!(paint(&menu, &mut text).len(), closed);
}

#[test]
fn every_frame_from_opening_to_closed_stays_affordable() {
    let mut menu = menu().with_themes(vec!["Default".into(), "Forest".into()], 0);
    let mut text = painter();
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    let mut most = 0;
    for frame in 0..180 {
        if frame == 80 {
            let chip = menu.theme_rect(1);
            menu.click(chip.x + 1.0, chip.y + 1.0);
        }
        if frame == 120 {
            menu.close();
        }
        menu.tick(1.0 / 60.0);
        most = most.max(paint(&menu, &mut text).len());
    }

    assert!(most < 9000, "{most} quads");
    assert!(menu.is_only_a_button());
}

/// The glass of the panel among what was painted.
fn glass(quads: &[Quad]) -> Rect {
    quads
        .iter()
        .find(|q| {
            let plain = q.blur.is_none() && q.gradient.is_none() && q.radius > 0.0;
            let below_bar = q.bounds.y > TITLE_BAR;
            plain && below_bar && q.bounds.w > 20.0 && q.bounds.h > 20.0 && q.bounds.w < WIDTH
        })
        .expect("no panel")
        .bounds
}

#[test]
fn the_panel_comes_out_of_the_button_and_lands_in_place() {
    let mut menu = menu();
    let mut text = painter();
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);

    run(&mut menu, 0.08);
    let leaving = glass(&paint(&menu, &mut text));
    run(&mut menu, 1.0);
    let landed = glass(&paint(&menu, &mut text));

    let rest = menu.panel_rect();
    assert!(leaving.w < rest.w / 2.0, "{leaving:?}");
    assert!(leaving.y + leaving.h / 2.0 < rest.y, "{leaving:?}");
    assert_eq!(landed, rest);
}

#[test]
fn a_small_panel_carries_no_pile_of_quads() {
    let mut menu = menu();
    let mut text = painter();
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    let mut small = 0;
    for frame in 0..150 {
        if frame == 90 {
            menu.close();
        }
        menu.tick(1.0 / 120.0);
        if menu.is_only_a_button() {
            break;
        }
        let quads = paint(&menu, &mut text);
        assert!(quads.iter().all(Quad::shows));
        // GPUI sorts overlapping quads slowly: a shrunken panel must not
        // bring its text along.
        let panel = menu.panel_rect();
        // The window's dim is as plain as the glass, but has square corners.
        let glass = quads.iter().find(|q| {
            let plain = q.gradient.is_none() && q.blur.is_none() && q.radius > 0.0;
            // The wave's rings are empty inside.
            plain && q.background.a > 0.0 && q.bounds.w > panel.w * 0.9 && q.bounds.w < WIDTH
        });
        if glass.is_none() {
            small += 1;
            assert!(quads.len() < 1500, "frame {frame}: {} quads", quads.len());
        }
    }
    assert!(small > 20, "{small}");
}

#[test]
fn a_closing_menu_takes_no_input_while_it_folds_away() {
    let mut menu = menu();
    let mut text = painter();
    open(&mut menu);
    let whole = glass(&paint(&menu, &mut text));

    menu.close();
    run(&mut menu, 0.2);

    assert!(!menu.is_open() && !menu.is_only_a_button());
    assert!(!menu.takes_key(0x100, 0x41));
    assert!(!menu.captures(10.0, 900.0));
    assert!(glass(&paint(&menu, &mut text)).w < whole.w);
}

#[test]
fn pressing_the_button_again_catches_a_closing_menu() {
    let mut menu = menu();
    let mut text = painter();
    open(&mut menu);
    menu.close();
    run(&mut menu, 0.25);

    let folded = glass(&paint(&menu, &mut text));
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    assert!(menu.is_open());
    // It goes on from the size it had, with no jump.
    menu.tick(1.0 / 120.0);
    let turning = glass(&paint(&menu, &mut text));
    assert!(
        (turning.w - folded.w).abs() < 30.0,
        "{folded:?} {turning:?}"
    );
    run(&mut menu, 1.0);

    assert_eq!(glass(&paint(&menu, &mut text)), menu.panel_rect());
}

#[test]
fn themes_share_a_line() {
    let names = ["Default", "Midnight", "Forest", "Rose", "Amber"];
    let mut menu = menu().with_themes(names.map(String::from).to_vec(), 0);
    open(&mut menu);
    let panel = menu.panel_rect();

    assert_eq!(menu.theme_rect(0).y, menu.theme_rect(4).y);
    assert!(panel.contains(menu.theme_rect(4).x, menu.theme_rect(4).y));
}

#[test]
fn edges_light_up_only_once_the_wave_reaches_them() {
    // Lights of the window border on its right and on its left edge.
    let lit = |age: f32| {
        let mut quads = Vec::new();
        Aura {
            size: (WIDTH, HEIGHT),
            origin: (WIDTH - 230.0, 17.0),
            palette: Palette::default(),
            age,
            flow: 0.0,
            strength: 1.0,
            folding: 0.0,
        }
        .paint(&mut quads);
        let at = |x: f32| {
            quads
                .iter()
                .filter(|q| q.blur == Some(8.0))
                .filter(|q| (q.bounds.x + q.bounds.w / 2.0 - x).abs() < 1.0)
                .count()
        };
        (at(WIDTH), at(0.0))
    };

    let (right, left) = lit(0.25);
    assert!(right > 0 && left == 0, "{right} {left}");
    let (right, left) = lit(2.0);
    assert!(right > 0 && left > 0);
}

#[test]
fn the_wave_has_no_bright_front_of_its_own() {
    // Lights away from the window's edges, opening or closing.
    let inside = |q: &&Quad| {
        let (x, y) = (q.bounds.x + q.bounds.w / 2.0, q.bounds.y + q.bounds.h / 2.0);
        let central = x > 100.0 && x < WIDTH - 100.0 && y > 100.0 && y < HEIGHT - 100.0;
        q.bounds.w < 200.0 && central
    };
    for (age, folding) in [(0.4, 0.0), (3.0, 0.4)] {
        let mut quads = Vec::new();
        Aura {
            size: (WIDTH, HEIGHT),
            origin: (WIDTH - 230.0, 17.0),
            palette: Palette::default(),
            age,
            flow: 0.0,
            strength: 1.0,
            folding,
        }
        .paint(&mut quads);
        assert_eq!(quads.iter().filter(inside).count(), 0, "{age} {folding}");
    }
}

#[test]
fn the_wave_fades_from_its_front_back_to_the_button() {
    let mut quads = Vec::new();
    Aura {
        size: (WIDTH, HEIGHT),
        origin: (WIDTH - 230.0, 17.0),
        palette: Palette::default(),
        age: 0.6,
        flow: 0.0,
        strength: 1.0,
        folding: 0.0,
    }
    .paint(&mut quads);
    // Its rings, front first.
    let rings: Vec<&Quad> = quads.iter().filter(|q| q.border_width > 0.0).collect();
    let alphas: Vec<f32> = rings.iter().map(|q| q.border_color.a).collect();
    let peak = (0..alphas.len())
        .max_by(|a, b| alphas[*a].total_cmp(&alphas[*b]))
        .expect("no wave");

    assert!(rings.windows(2).all(|w| w[0].bounds.w > w[1].bounds.w));
    assert!(alphas[0] < alphas[peak] / 4.0, "a lit line leads the wave");
    assert!(alphas[peak..].windows(2).all(|w| w[0] >= w[1]));
    assert!(alphas[alphas.len() - 1] < 0.01);
    assert_ne!(
        rings[peak].border_color.h,
        rings[rings.len() - 5].border_color.h
    );
}

#[test]
fn the_wave_comes_back_as_the_menu_closes() {
    let widest = |folding: f32| {
        let mut quads = Vec::new();
        Aura {
            size: (WIDTH, HEIGHT),
            origin: (WIDTH - 230.0, 17.0),
            palette: Palette::default(),
            age: 5.0,
            flow: 0.0,
            strength: 1.0,
            folding,
        }
        .paint(&mut quads);
        quads
            .iter()
            .filter(|q| q.border_width > 0.0)
            .map(|q| q.bounds.w)
            .fold(0.0, f32::max)
    };

    assert_eq!(widest(0.0), 0.0, "the open menu keeps no wave");
    assert!(widest(0.25) > widest(0.5) && widest(0.5) > 0.0);
    assert_eq!(widest(1.0), 0.0);
}

#[test]
fn the_menu_itself_has_no_glows_or_gradients() {
    let mut menu = menu().with_themes(vec!["Default".into(), "Forest".into()], 0);
    let mut text = painter();
    open(&mut menu);
    let panel = menu.panel_rect();
    menu.pointer_moved(panel.x + 60.0, panel.y + 100.0);
    run(&mut menu, 0.5);

    // The frame and everything inside it; the dark shadow around is as wide
    // as the panel and is left out.
    let fancy: Vec<Quad> = paint(&menu, &mut text)
        .into_iter()
        .filter(|q| q.gradient.is_some() || (q.blur.is_some() && q.bounds.w < panel.w))
        .filter(|q| q.bounds.w < panel.w + 8.0)
        .filter(|q| panel.contains(q.bounds.x + 4.0, q.bounds.y + 4.0))
        .collect();

    assert!(fancy.is_empty(), "{fancy:?}");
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

/// Writes a timeline of the menu as primitives, 30 frames a second: opening,
/// a row pointed at, a plugin switched, another theme, a settings page and
/// closing. `dev/tools/preview.py` turns it into an animation.
#[test]
#[ignore = "manual preview helper"]
fn dump_menu_frames() {
    let mut settings = plugin("Panel", "A panel of its own on the right", true);
    settings.settings = vec![Setting {
        key: "compact".into(),
        label: "Compact".into(),
        control: Control::Toggle(true),
    }];
    let names = ["Default", "Midnight", "Forest", "Rose", "Amber"];
    let mut menu = menu_of(vec![
        plugin("Logger", "Logs gateway and REST metadata", true),
        plugin("Message editor", "Completes text while typing", false),
        plugin("No analytics", "Empties Discord's usage reports", true),
        settings,
    ])
    .with_themes(names.map(String::from).to_vec(), 0)
    .with_accents(vec![None, Some(0.58), Some(0.40), Some(0.93), Some(0.08)]);
    let size = std::env::var("DEXCORD_MENU_SIZE").unwrap();
    let (w, h) = size.split_once('x').unwrap();
    let (w, h): (f32, f32) = (w.parse().unwrap(), h.parse().unwrap());
    menu.set_viewport(w, h);
    let mut text = painter();

    let mut bytes = Vec::new();
    for frame in 0..165u32 {
        let fit = menu.fit();
        let panel = menu.panel_rect();
        let row = |index: f32| {
            (
                (panel.x + 150.0) * fit,
                (panel.y + 108.0 + 56.0 * index) * fit,
            )
        };
        let middle = |area: Rect| ((area.x + area.w / 2.0) * fit, (area.y + area.h / 2.0) * fit);
        let press = |menu: &mut Menu, (x, y): (f32, f32)| {
            menu.pointer_moved(x, y);
            menu.click(x, y);
        };
        match frame {
            6 => {
                let at = middle_of_button(&menu);
                press(&mut menu, at);
            }
            48 => menu.pointer_moved(row(1.0).0, row(1.0).1),
            60 => press(&mut menu, row(1.0)),
            78 => {
                let at = middle(menu.theme_rect(3));
                press(&mut menu, at);
            }
            105 => {
                let at = middle(menu.options_rect(3));
                press(&mut menu, at);
            }
            123 => {
                let at = middle(menu.back_rect());
                press(&mut menu, at);
            }
            138 => menu.close(),
            _ => {}
        }
        for _ in 0..2 {
            menu.tick(1.0 / 60.0);
        }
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
    assert!(menu.clickable(panel.x + 60.0, panel.y + 100.0));
    // Outside the panel a press only closes the menu.
    assert!(!menu.clickable(10.0, 500.0));
}
