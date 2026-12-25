//! The wave that plays when the menu opens.

use dexnative::ui::menu::Menu;
use dexnative::ui::quad::Quad;
use dexnative::ui::ripple::{Ripple, DURATION};

const SIZE: (f32, f32) = (1920.0, 1080.0);
const ORIGIN: (f32, f32) = (1686.0, 17.0);

/// The effect `age` seconds after its start.
fn at(age: f32) -> Vec<Quad> {
    let mut ripple = Ripple::default();
    ripple.start();
    ripple.step(age);
    let mut quads = Vec::new();
    ripple.paint(ORIGIN, SIZE, 0.65, &mut quads);
    quads
}

/// The large tinted circles, as opposed to the dots of the strokes.
fn discs(quads: &[Quad]) -> usize {
    quads.iter().filter(|q| q.bounds.w > 20.0).count()
}

#[test]
fn it_ends_on_its_own_and_then_paints_nothing() {
    let mut ripple = Ripple::default();
    ripple.start();
    assert!(ripple.step(DURATION / 2.0));
    assert!(!ripple.step(DURATION));

    let mut quads = Vec::new();
    ripple.paint(ORIGIN, SIZE, 0.65, &mut quads);
    assert!(quads.is_empty());
}

#[test]
fn the_wavy_stroke_outlives_the_color_in_the_middle() {
    assert_eq!(discs(&at(0.4)), 3);
    let late = at(1.15);
    assert_eq!(discs(&late), 0);
    assert!(!late.is_empty());
}

#[test]
fn only_dots_inside_the_window_are_drawn() {
    for step in 1..25 {
        let quads = at(step as f32 * 0.05);
        assert!(quads.len() < 8000, "{} quads", quads.len());
        assert!(quads.iter().filter(|q| q.bounds.w < 20.0).all(|q| {
            q.bounds.x > -10.0
                && q.bounds.y > -10.0
                && q.bounds.x < SIZE.0 + 10.0
                && q.bounds.y < SIZE.1 + 10.0
        }));
    }
}

#[test]
fn opening_the_menu_starts_it_and_closing_stops_it() {
    let mut menu = Menu::new(Vec::new());
    let button = menu.button_rect(SIZE.0);
    let paint = |menu: &Menu| {
        let mut quads = Vec::new();
        menu.paint_backdrop(SIZE, &mut quads);
        quads.len()
    };

    menu.click(button.x + 1.0, button.y + 1.0, SIZE.0);
    menu.tick(0.3);
    assert!(paint(&menu) > 0);

    menu.click(button.x + 1.0, button.y + 1.0, SIZE.0);
    assert_eq!(paint(&menu), 0);
}

/// Writes frames of the opening as raw quad records for an offline preview.
#[test]
#[ignore = "manual preview helper"]
fn dump_ripple_frames() {
    let mut out = String::new();
    for age in [0.1f32, 0.3, 0.55, 0.8, 1.0, 1.2] {
        out.push_str("frame\n");
        for q in at(age) {
            let (b, c, e) = (q.bounds, q.background, q.border_color);
            out.push_str(&format!(
                "{} {} {} {} {} {} {} {} {} {} {} {} {} {}\n",
                b.x, b.y, b.w, b.h, q.radius, c.h, c.s, c.l, c.a, q.border_width, e.h, e.s, e.l, e.a
            ));
        }
    }
    std::fs::write(std::env::var("DEXCORD_RIPPLE_DUMP").unwrap(), out).unwrap();
}
