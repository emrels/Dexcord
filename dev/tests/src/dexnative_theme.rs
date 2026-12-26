//! Theme color mapping, theme files and the theme buttons of the menu.

use dexnative::ui::menu::{Menu, MenuAction};
use dexnative::ui::palette::{Palette, Shift};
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
        radius: None,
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
    theme().apply(&mut themed, 1.0);
    let at = |offset: usize| f32::from_le_bytes(themed[offset..offset + 4].try_into().unwrap());
    assert_eq!([at(0x38), at(0x78)], [0.4, 0.9]);

    let mut other: [u8; QUAD_SIZE] = bytes[..QUAD_SIZE].try_into().unwrap();
    other[0] = 7;
    let before = other;
    theme().apply(&mut other, 1.0);
    assert_eq!(other, before);
}

/// The corner radius a 100x40 quad with `radius` ends up with.
fn reshaped(theme: &Theme, radius: f32, scale: f32) -> f32 {
    let area = Rect::new(0.0, 0.0, 100.0, 40.0);
    let bytes = Quad::fill(area, SURFACE)
        .rounded(radius)
        .to_primitive(area)
        .0;
    let mut quad: [u8; QUAD_SIZE] = bytes[..QUAD_SIZE].try_into().unwrap();
    theme.apply(&mut quad, scale);
    let corners: Vec<f32> = [0x88, 0x8c, 0x90, 0x94]
        .iter()
        .map(|&at| f32::from_le_bytes(quad[at..at + 4].try_into().unwrap()))
        .collect();
    assert!(corners.iter().all(|corner| *corner == corners[0]));
    corners[0]
}

#[test]
fn rounded_corners_take_the_theme_radius() {
    let soft = Theme {
        radius: Some(4.0),
        ..theme()
    };

    assert_eq!(reshaped(&soft, 8.0, 1.0), 4.0);
    assert_eq!(reshaped(&soft, 8.0, 1.5), 6.0);
    // Square corners and pills are shapes of their own.
    assert_eq!(reshaped(&soft, 0.0, 1.0), 0.0);
    assert_eq!(reshaped(&soft, 20.0, 1.0), 20.0);
    assert_eq!(reshaped(&theme(), 8.0, 1.0), 8.0);
}

#[test]
fn reshaping_twice_is_the_same_as_once() {
    for radius in [0.0, 3.0, 19.8, 20.0, 30.0] {
        let soft = Theme {
            radius: Some(radius),
            ..theme()
        };
        for start in [0.0, 2.0, 8.0, 20.0] {
            let once = reshaped(&soft, start, 1.0);
            assert_eq!(reshaped(&soft, once, 1.0), once, "{radius} from {start}");
        }
    }
}

#[test]
fn a_radius_alone_is_a_change() {
    let only = Theme {
        surface: None,
        accent: None,
        radius: Some(2.0),
        ..theme()
    };
    let nothing = Theme {
        radius: None,
        ..only.clone()
    };

    assert!(only.changes_anything());
    assert!(!nothing.changes_anything());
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
    menu.set_viewport(1920.0, 1080.0);
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);

    let chip = menu.theme_rect(1);
    let action = menu.click(chip.x + 1.0, chip.y + 1.0);

    assert_eq!(action, Some(MenuAction::SetTheme(1)));
}

/// Which twelfths of the color wheel some hues fall in.
fn twelfths(hues: impl Iterator<Item = f32>) -> usize {
    hues.map(|hue| (hue * 12.0) as usize % 12)
        .collect::<std::collections::HashSet<_>>()
        .len()
}

#[test]
fn a_change_of_colors_goes_through_all_of_them_from_dark_to_light() {
    let at = |done: f32| {
        Palette {
            accent: Some(0.6),
            shift: Some(Shift {
                from: Some(0.0),
                done,
            }),
        }
        .at(0.0, 1.0)
    };
    let steps = || (0..=100).map(|step| at(step as f32 / 100.0));
    let settled = |accent| Palette {
        accent: Some(accent),
        shift: None,
    };

    assert_eq!(twelfths(steps().map(|c| c.h)), 12);
    assert!(steps().any(|c| c.l < 0.15) && steps().any(|c| c.l > 0.85));
    assert!((at(0.0).h - settled(0.0).at(0.0, 1.0).h).abs() < 0.001);
    assert!((at(1.0).h - settled(0.6).at(0.0, 1.0).h).abs() < 0.001);
}

#[test]
fn discord_goes_through_every_hue_to_the_new_theme() {
    let themes = load_themes(std::path::Path::new("no such directory"));
    let (default, rose) = (&themes[0], &themes[3]);
    let steps = || (0..100).map(|step| default.toward(rose, step as f32 / 100.0));

    assert_eq!(twelfths(steps().filter_map(|t| t.accent)), 12);
    assert_eq!(twelfths(steps().filter_map(|t| Some(t.surface?.hue))), 12);
    assert!(steps().all(|t| t.surface.is_some_and(|s| s.saturation <= 0.45)));
    assert_eq!(&default.toward(rose, 1.0), rose);
    assert!(!rose.toward(default, 1.0).changes_anything());
}

#[test]
fn choosing_a_theme_runs_the_change_once() {
    let mut menu = Menu::new(Vec::new()).with_themes(vec!["One".into(), "Two".into()], 0);
    menu.set_viewport(1920.0, 1080.0);
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    assert_eq!(menu.theme_change(), None);

    let chip = menu.theme_rect(1);
    menu.click(chip.x + 1.0, chip.y + 1.0);
    menu.tick(0.5);
    let part = menu.theme_change().expect("no change under way");
    assert!(part > 0.0 && part < 1.0, "{part}");

    menu.tick(3.0);
    assert_eq!(menu.theme_change(), None);
}
