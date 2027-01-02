//! The menu's colors, worked out from whatever lies under its button.

use dexnative::ui::quad::Hsla;
use dexnative::ui::tones::{contrast, Tones};

/// Least contrast of a control's parts.
const VISIBLE: f32 = 2.99;
/// The accents of the shipped themes, as the switches have them.
const ACCENTS: [f32; 5] = [0.652, 0.57, 0.40, 0.93, 0.07];

/// Greys from black to white, every hue at several depths, and each accent
/// itself.
fn grounds() -> Vec<Hsla> {
    let greys = (0..=20).map(|i| Hsla::new(0.0, 0.0, i as f32 / 20.0, 1.0));
    let colors = (0..24).flat_map(|hue| {
        [0.1, 0.25, 0.4, 0.5, 0.6, 0.75, 0.9]
            .map(|lightness| Hsla::new(hue as f32 / 24.0, 0.8, lightness, 1.0))
    });
    let accents = ACCENTS.map(|hue| Hsla::new(hue, 0.92, 0.66, 1.0));
    greys.chain(colors).chain(accents).collect()
}

#[test]
fn the_panel_is_the_ground_itself() {
    for ground in grounds() {
        assert_eq!(Tones::on(ground).surface, ground);
    }
}

#[test]
fn text_and_controls_stand_out_on_any_ground() {
    for ground in grounds() {
        let tones = Tones::on(ground);
        for behind in [tones.surface, tones.hover] {
            let (text, line) = (contrast(tones.text, behind), contrast(tones.line, behind));
            assert!(text >= 4.5, "text {text} on {ground:?}");
            assert!(line >= 2.99, "line {line} on {ground:?}");
        }
        for behind in [tones.surface, tones.hover, tones.chip] {
            let faint = contrast(tones.faint, behind);
            assert!(faint >= 4.49, "faint {faint} on {ground:?}");
            assert!(contrast(tones.text, behind) >= 4.49, "{ground:?}");
        }
        assert!(contrast(tones.edge, tones.surface) >= 1.5, "{ground:?}");
    }
}

#[test]
fn a_switched_on_switch_never_melts_into_the_ground() {
    for ground in grounds() {
        let tones = Tones::on(ground);
        for hue in ACCENTS {
            let lit = tones.accent(Hsla::new(hue, 0.92, 0.66, 1.0));
            let track = contrast(lit, tones.surface).min(contrast(lit, tones.hover));
            assert!(track >= 2.99, "{track} for {hue} on {ground:?}");
            assert!(contrast(Tones::on_top(lit), lit) >= VISIBLE);
            assert_eq!(lit.h, hue);
        }
    }
}

#[test]
fn an_accent_that_already_shows_is_left_alone() {
    let tones = Tones::on(Hsla::new(0.72, 0.745, 0.032, 1.0));
    let blurple = Hsla::new(0.652, 0.92, 0.66, 1.0);

    assert_eq!(tones.accent(blurple), blurple);
}
