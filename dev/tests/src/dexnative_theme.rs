//! Theme color mapping, theme files and the theme buttons of the menu.

use dexnative::ui::menu::{Menu, MenuAction};
use dexnative::ui::quad::{Hsla, Quad, Rect};
use dexnative::ui::theme::{load_themes, Theme, Tint, QUAD_SIZE};
use tempfile::tempdir;

/// One of the surface colors Discord 2.0.102170 draws.
const SURFACE: Hsla = Hsla::new(0.68, 0.47, 0.16, 1.0);
const BLURPLE: Hsla = Hsla::new(0.652, 0.86, 0.65, 1.0);
const TEXT: Hsla = Hsla::new(0.0, 0.0, 0.95, 1.0);

fn theme() -> Theme {
    Theme {
        name: "test".into(),
        surface: Some(Tint {
            hue: 0.4,
            saturation: 0.9,
        }),
        accent: Some(0.9),
    }
}

#[test]
fn surfaces_and_accent_change_tone_but_not_lightness() {
    let surface = theme().recolor(SURFACE);
    assert_eq!((surface.h, surface.s, surface.l), (0.4, 0.45, SURFACE.l));
    assert_eq!(theme().recolor(BLURPLE), Hsla { h: 0.9, ..BLURPLE });
    assert_eq!(theme().recolor(TEXT), TEXT);
}

#[test]
fn recoloring_twice_is_the_same_as_once() {
    for color in [SURFACE, BLURPLE, TEXT] {
        let once = theme().recolor(color);
        assert_eq!(theme().recolor(once), once);
    }
}

#[test]
fn only_quads_are_rewritten() {
    let quad = Quad::fill(Rect::new(0.0, 0.0, 1.0, 1.0), SURFACE).bordered(1.0, BLURPLE);
    let bytes = quad.to_primitive(Rect::new(0.0, 0.0, 9.0, 9.0)).0;
    let mut themed: [u8; QUAD_SIZE] = bytes[..QUAD_SIZE].try_into().unwrap();
    theme().apply(&mut themed);
    let at = |offset: usize| f32::from_le_bytes(themed[offset..offset + 4].try_into().unwrap());
    assert_eq!([at(0x38), at(0x78)], [0.4, 0.9]);

    let mut other: [u8; QUAD_SIZE] = bytes[..QUAD_SIZE].try_into().unwrap();
    other[0] = 7;
    let before = other;
    theme().apply(&mut other);
    assert_eq!(other, before);
}

#[test]
fn theme_files_are_added_after_the_built_in_ones() {
    let dir = tempdir().unwrap();
    std::fs::write(
        dir.path().join("mine.json"),
        "\u{feff}{\"name\":\"Mine\",\"accent\":0.2}",
    )
    .unwrap();
    std::fs::write(dir.path().join("broken.json"), "not json").unwrap();

    let themes = load_themes(dir.path());

    assert_eq!(themes[0].name, "Default");
    assert_eq!(themes.last().unwrap().name, "Mine");
    assert_eq!(
        themes.len(),
        load_themes(&dir.path().join("none")).len() + 1
    );
}

#[test]
fn clicking_a_theme_button_selects_it() {
    let names = vec!["Default".into(), "Forest".into()];
    let mut menu = Menu::new(Vec::new()).with_themes(names, 0);
    let width = 1920.0;
    let button = menu.button_rect(width);
    menu.click(button.x + 1.0, button.y + 1.0, width);

    let chip = menu.theme_rect(width, 1);
    let action = menu.click(chip.x + 1.0, chip.y + 1.0, width);

    assert_eq!(action, Some(MenuAction::SetTheme(1)));
}
