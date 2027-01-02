//! The parked animation: a panel flying out of its button and back.

use crate::dexnative_menu::WIDTH;
use dexnative::ui::palette::Palette;
use dexnative::ui::quad::{Hsla, Quad, Rect};
use dexnative::ui::wave::flight::Flight;

const BUTTON: Rect = Rect::new(WIDTH - 292.0, 4.0, 88.0, 26.0);
const PANEL: Rect = Rect::new(720.0, 340.0, 480.0, 400.0);

fn flight(age: f32, folding: f32) -> Flight {
    Flight {
        button: BUTTON,
        panel: PANEL,
        fit: 1.0,
        open: folding == 0.0,
        age,
        folding,
        flow: 0.0,
        palette: Palette::default(),
    }
}

#[test]
fn the_panel_comes_out_of_the_button_and_lands_in_place() {
    let leaving = flight(0.1, 0.0).pose();
    let landed = flight(3.0, 0.0).pose();

    assert!(leaving.scale < 0.5, "{leaving:?}");
    assert!(leaving.center.1 < PANEL.y, "{leaving:?}");
    assert!((landed.scale - 1.0).abs() < 0.001);
    assert!((landed.center.0 - (PANEL.x + PANEL.w / 2.0)).abs() < 0.5);
    assert!((landed.center.1 - (PANEL.y + PANEL.h / 2.0)).abs() < 0.5);
}

#[test]
fn it_folds_back_into_the_button() {
    let folded = flight(3.0, 1.0).pose();

    assert!(folded.scale < 0.1, "{folded:?}");
    assert!((folded.center.0 - (BUTTON.x + BUTTON.w / 2.0)).abs() < 0.5);
    assert!((folded.center.1 - (BUTTON.y + BUTTON.h / 2.0)).abs() < 0.5);
}

#[test]
fn its_glass_lights_and_sparks_still_paint() {
    let mut quads: Vec<Quad> = Vec::new();
    let opening = flight(0.4, 0.0);
    opening.paint_glass(Hsla::new(0.0, 0.0, 0.1, 1.0), &mut quads);
    opening.paint_wake(&mut quads);
    opening.paint_button(Hsla::new(0.0, 0.0, 0.2, 1.0), 0.0, &mut quads);
    assert!(quads.len() > 20, "{}", quads.len());

    quads.clear();
    flight(3.0, 0.5).paint_spark_home(&mut quads);
    flight(3.0, 0.9).paint_sparks(&mut quads);
    assert!(quads.len() > 20, "{}", quads.len());
}
