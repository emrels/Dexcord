//! How the menu opens: its button stretches into a box and draws back.

use crate::dexnative_menu::{menu, menu_of, open, paint, painter, plugin, run, HEIGHT, WIDTH};
use dexnative::ui::menu::Menu;
use dexnative::ui::quad::Quad;

/// A menu with more plugins than the repository ships, and five themes.
fn crowded() -> Menu {
    let row = |i| plugin(&format!("plugin-{i}"), "Does one thing to Discord", true);
    let themes = ["Default", "Midnight", "Forest", "Rose", "Amber"];
    menu_of((0..7).map(row).collect()).with_themes(themes.map(String::from).to_vec(), 0)
}

fn press_button(menu: &mut Menu) {
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
}

// GPUI took under 2 ms to file 6000 quads on the machine this was tuned on.
#[test]
fn every_frame_from_opening_to_closed_stays_affordable() {
    let mut menu = crowded();
    let mut text = painter();
    press_button(&mut menu);
    let mut most = 0;
    for frame in 0..60 {
        if frame == 30 {
            menu.close();
        }
        menu.tick(1.0 / 60.0);
        let quads = paint(&menu, &mut text);
        assert!(quads.iter().all(Quad::shows));
        most = most.max(quads.len());
    }

    assert!(most < 6_000, "{most} quads");
    assert!(menu.is_only_a_button());
}

#[test]
fn the_box_grows_out_of_the_button_and_lands_in_place() {
    let mut menu = menu();
    let button = menu.button_rect();
    press_button(&mut menu);

    menu.tick(1.0 / 60.0);
    let leaving = menu.box_rect();
    run(&mut menu, 0.5);
    let landed = menu.box_rect();

    assert_eq!(leaving.y, button.y + button.h);
    assert!(leaving.h < landed.h / 2.0, "{leaving:?} {landed:?}");
    assert!(
        leaving.w > button.w && leaving.w < landed.w,
        "{leaving:?} {landed:?}"
    );
    assert_eq!(landed, menu.panel_rect());
}

#[test]
fn nothing_in_the_box_shows_past_it_while_it_opens() {
    let mut menu = crowded();
    let mut text = painter();
    press_button(&mut menu);
    run(&mut menu, 0.07);
    let boxed = menu.box_rect();
    assert!(boxed.h > 40.0 && boxed.h < menu.panel_rect().h);

    let low = boxed.y + boxed.h;
    let past: Vec<Quad> = paint(&menu, &mut text)
        .into_iter()
        .filter(|q| q.blur.is_none() && q.bounds.y > low + 1.0)
        .filter(|q| q.clip.map_or(true, |clip| clip.y + clip.h > low + 1.0))
        .collect();

    assert!(past.is_empty(), "{past:?}");
}

#[test]
fn the_box_keeps_to_its_button_and_away_from_the_edges() {
    for (width, height) in [
        (WIDTH, HEIGHT),
        (960.0, 600.0),
        (420.0, 700.0),
        (1280.0, 260.0),
    ] {
        let mut menu = crowded();
        menu.set_viewport(width, height);
        open(&mut menu);
        let (button, boxed) = (menu.button_rect(), menu.box_rect());

        assert!((boxed.y - (button.y + button.h)).abs() < 0.5, "{boxed:?}");
        assert!(
            boxed.x >= 11.5 && boxed.x + boxed.w <= width - 11.5,
            "{boxed:?}"
        );
        assert!(boxed.y + boxed.h <= height - 11.5, "{boxed:?}");
        assert!(boxed.x <= button.x && boxed.x + boxed.w >= button.x + button.w);
    }
}

#[test]
fn the_box_is_centred_under_the_button_where_there_is_room() {
    let mut menu = crowded();
    open(&mut menu);
    let (button, boxed) = (menu.button_rect(), menu.box_rect());
    assert!((boxed.x + boxed.w / 2.0 - button.x - button.w / 2.0).abs() <= 1.0);

    // Too close to the left edge to be centred: it slides, still attached.
    menu.set_viewport(420.0, HEIGHT);
    let (button, boxed) = (menu.button_rect(), menu.box_rect());
    assert!(boxed.x + boxed.w / 2.0 > button.x + button.w / 2.0 + 1.0);
}

#[test]
fn a_closing_menu_takes_no_input_while_it_draws_back() {
    let mut menu = menu();
    open(&mut menu);
    let whole = menu.box_rect();

    menu.close();
    run(&mut menu, 0.07);

    assert!(!menu.is_open() && !menu.is_only_a_button());
    assert!(!menu.takes_key(0x100, 0x41));
    assert!(!menu.captures(10.0, 900.0));
    assert!(!menu.captures(whole.x + 20.0, whole.y + 40.0));
    assert!(menu.box_rect().h < whole.h);
}

#[test]
fn pressing_the_button_again_catches_a_closing_menu() {
    let mut menu = menu();
    open(&mut menu);
    menu.close();
    run(&mut menu, 0.07);

    let back = menu.box_rect();
    press_button(&mut menu);
    assert!(menu.is_open());
    // It goes on from the size it had, with no jump to nothing.
    menu.tick(1.0 / 240.0);
    assert!(menu.box_rect().h >= back.h, "{back:?}");
    run(&mut menu, 0.5);

    assert_eq!(menu.box_rect(), menu.panel_rect());
}

#[test]
fn an_open_menu_at_rest_asks_for_no_frames() {
    let mut menu = menu();
    open(&mut menu);
    assert!(!menu.tick(1.0 / 60.0));

    menu.pointer_moved(10.0, 500.0);
    assert!(menu.tick(0.0));
    assert!(!menu.tick(0.0));
}
