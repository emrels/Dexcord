//! How the menu opens: its button stretches downward and swells as it goes.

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

/// The lowest point of the stretched shape.
fn bottom(menu: &Menu) -> f32 {
    let (stem, body) = menu.shape();
    (stem.y + stem.h).max(body.y + body.h)
}

#[test]
fn the_button_stretches_down_and_swells_at_once() {
    let mut menu = menu();
    let button = menu.button_rect();
    let (stem, body) = menu.shape();
    assert_eq!(stem, button);
    assert_eq!(body.h, 0.0);
    press_button(&mut menu);

    run(&mut menu, 0.035);
    let (stem, body) = menu.shape();
    // The button keeps its width while what hangs from it already spreads.
    assert_eq!((stem.x, stem.y, stem.w), (button.x, button.y, button.w));
    assert!(bottom(&menu) > button.y + button.h + 20.0, "{body:?}");
    assert!(body.x < button.x && body.w > button.w + 30.0, "{body:?}");

    run(&mut menu, 1.0);
    let (stem, body) = menu.shape();
    assert_eq!(body, menu.panel_rect());
    assert_eq!((stem.x, stem.y, stem.w), (button.x, button.y, button.w));
}

#[test]
fn it_springs_a_little_past_and_settles_but_closes_straight() {
    let mut menu = crowded();
    press_button(&mut menu);
    let full = menu.panel_rect();
    let mut sizes = Vec::new();
    for _ in 0..60 {
        menu.tick(1.0 / 60.0);
        sizes.push(menu.shape().1.h);
    }
    let most = sizes.iter().copied().fold(0.0, f32::max);
    assert!(
        most > full.h + 2.0 && most < full.h * 1.08,
        "{most} {}",
        full.h
    );
    assert_eq!(sizes[59], full.h);
    // Most of the way there within a sixth of a second.
    assert!(sizes[9] > full.h * 0.8, "{}", sizes[9]);

    menu.close();
    let mut last = bottom(&menu);
    while !menu.is_only_a_button() {
        menu.tick(1.0 / 60.0);
        let now = bottom(&menu);
        assert!(now <= last, "{now} {last}");
        last = now;
    }
    assert_eq!(menu.shape().0, menu.button_rect());
}

#[test]
fn nothing_in_the_box_shows_past_it_while_it_opens() {
    let mut menu = crowded();
    let mut text = painter();
    press_button(&mut menu);
    run(&mut menu, 0.1);
    let body = menu.shape().1;
    assert!(body.h > 40.0 && body.h < menu.panel_rect().h);

    let low = body.y + body.h;
    let past: Vec<Quad> = paint(&menu, &mut text)
        .into_iter()
        .filter(|q| q.blur.is_none() && q.bounds.y > low + 1.5)
        .filter(|q| q.clip.map_or(true, |clip| clip.y + clip.h > low + 1.0))
        .collect();

    assert!(past.is_empty(), "{past:?}");
}

#[test]
fn the_panel_hangs_under_the_title_bar_and_keeps_off_the_edges() {
    for (width, height) in [
        (WIDTH, HEIGHT),
        (960.0, 600.0),
        (420.0, 700.0),
        (1280.0, 260.0),
    ] {
        let mut menu = crowded();
        menu.set_viewport(width, height);
        open(&mut menu);
        let (button, body) = (menu.button_rect(), menu.shape().1);

        // Below the title bar, so its buttons and the window's stay in reach.
        assert!(body.y >= 34.0, "{body:?}");
        assert!(
            body.x >= 11.5 && body.x + body.w <= width - 11.5,
            "{body:?}"
        );
        assert!(body.y + body.h <= height - 11.5, "{body:?}");
        assert!(body.x <= button.x && body.x + body.w >= button.x + button.w);
    }
}

#[test]
fn the_neck_is_the_buttons_and_folds_the_menu_back() {
    let mut menu = menu();
    let button = menu.button_rect();
    open(&mut menu);
    let neck = (button.x + 5.0, button.y + button.h + 3.0);
    assert!(menu.holds(neck.0, neck.1));
    // Beside the neck the title bar stays Discord's.
    assert!(!menu.holds(button.x - 20.0, button.y + 5.0));

    assert_eq!(menu.click(neck.0, neck.1), None);
    assert!(!menu.is_open());
}

#[test]
fn a_closing_menu_takes_no_input_while_it_draws_back() {
    let mut menu = menu();
    open(&mut menu);
    let whole = menu.shape().1;

    menu.close();
    run(&mut menu, 0.07);

    assert!(!menu.is_open() && !menu.is_only_a_button());
    assert!(!menu.takes_key(0x100, 0x41));
    assert!(!menu.captures(10.0, 900.0));
    assert!(!menu.holds(whole.x + 20.0, whole.y + 10.0));
    assert!(menu.shape().1.h < whole.h);
}

#[test]
fn pressing_the_button_again_catches_a_closing_menu() {
    let mut menu = menu();
    open(&mut menu);
    menu.close();
    run(&mut menu, 0.07);

    let back = menu.shape().1;
    press_button(&mut menu);
    assert!(menu.is_open());
    // It goes on from the size it had, with no jump to nothing.
    menu.tick(1.0 / 240.0);
    assert!((menu.shape().1.h - back.h).abs() < 20.0, "{back:?}");
    run(&mut menu, 1.0);

    assert_eq!(menu.shape().1, menu.panel_rect());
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
