//! Management menu behavior and primitive encoding.

use dexnative::ui::menu::{Menu, MenuAction, PluginRow};
use dexnative::ui::quad::{Hsla, Quad, Rect};
use dexnative::ui::text::TextPainter;

const WIDTH: f32 = 1920.0;

fn menu() -> Menu {
    Menu::new(vec![PluginRow {
        name: "logger".into(),
        description: "Logs metadata".into(),
        enabled: true,
    }])
}

fn settle(menu: &mut Menu) {
    for _ in 0..200 {
        if !menu.tick(1.0 / 60.0) {
            return;
        }
    }
    panic!("animation never settled");
}

fn painter() -> TextPainter {
    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf").unwrap();
    TextPainter::new(&font).unwrap()
}

fn paint(menu: &Menu, text: &mut TextPainter) -> Vec<Quad> {
    let mut quads = Vec::new();
    menu.paint(WIDTH, text, &mut quads);
    quads
}

fn open(menu: &mut Menu) {
    let button = menu.button_rect(WIDTH);
    menu.click(button.x + 1.0, button.y + 1.0, WIDTH);
    settle(menu);
}

#[test]
fn closed_menu_only_captures_its_button() {
    let menu = menu();
    let button = menu.button_rect(WIDTH);

    assert!(menu.captures(button.x + 1.0, button.y + 1.0, WIDTH));
    assert!(!menu.captures(button.x, button.y + 120.0, WIDTH));
}

#[test]
fn clicking_a_row_toggles_the_plugin() {
    let mut menu = menu();
    open(&mut menu);
    let button = menu.button_rect(WIDTH);

    // First row: below the button, the panel gap and the header.
    let action = menu.click(button.x, button.y + button.h + 8.0 + 90.0, WIDTH);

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

    assert_eq!(menu.click(10.0, 900.0, WIDTH), None);
    assert!(!menu.is_open());
}

#[test]
fn opening_adds_the_panel_to_the_frame() {
    let mut menu = menu();
    let mut text = painter();
    let closed = paint(&menu, &mut text).len();

    open(&mut menu);

    assert!(paint(&menu, &mut text).len() > closed + 100);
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

/// Writes the open menu's primitives to `DEXCORD_MENU_DUMP` for a live preview.
#[test]
#[ignore = "manual preview helper"]
fn dump_open_menu_primitives() {
    let row = |name: &str, description: &str, enabled| PluginRow {
        name: name.into(),
        description: description.into(),
        enabled,
    };
    let mut menu = Menu::new(vec![
        row("Logger", "Logs gateway and REST metadata", true),
        row(
            "Gateway test",
            "Validation fixture for frame changes",
            false,
        ),
        row("Theme", "Custom colours for Discord", true),
        row(
            "UI hider",
            "Hides buttons and sections you do not need",
            false,
        ),
    ]);
    open(&mut menu);
    let mask = Rect::new(0.0, 0.0, WIDTH, 1032.0);
    let bytes: Vec<u8> = paint(&menu, &mut painter())
        .iter()
        .flat_map(|quad| quad.to_primitive(mask).0)
        .collect();
    std::fs::write(std::env::var("DEXCORD_MENU_DUMP").unwrap(), bytes).unwrap();
}
