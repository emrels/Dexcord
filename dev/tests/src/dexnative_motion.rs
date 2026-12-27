//! How the menu moves: out of its button, into place and back again.

use crate::dexnative_menu::{menu, menu_of, open, paint, painter, plugin, run, WIDTH};
use dexnative::ui::menu::{Menu, TITLE_BAR};
use dexnative::ui::quad::{Quad, Rect};

/// A menu as full as the repository ships it: seven plugins, five themes.
fn crowded() -> Menu {
    let row = |i| plugin(&format!("plugin-{i}"), "Does one thing to Discord", true);
    let themes = ["Default", "Midnight", "Forest", "Rose", "Amber"];
    menu_of((0..7).map(row).collect()).with_themes(themes.map(String::from).to_vec(), 0)
}

// GPUI took under 2 ms to file 6000 quads on the machine this was tuned on.
#[test]
fn every_frame_from_opening_to_closed_stays_affordable() {
    let mut menu = crowded();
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

    assert!(most < 12_000, "{most} quads");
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
    let mut menu = crowded();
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
        // Below 0.65 of its width the panel is well past being legible. The
        // window's dim is as plain as the glass, but has square corners.
        let glass = quads.iter().find(|q| {
            let plain = q.gradient.is_none() && q.blur.is_none() && q.radius > 0.0;
            // The wave's rings are empty inside.
            plain && q.background.a > 0.0 && q.bounds.w > panel.w * 0.65 && q.bounds.w < WIDTH
        });
        if glass.is_none() {
            small += 1;
            // The wave's tiles are cut apart, so they pile up on nothing.
            let piled = quads.iter().filter(|q| q.clip.is_none()).count();
            assert!(piled < 1500, "frame {frame}: {piled} quads");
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
