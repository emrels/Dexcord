//! When the Dexcord button belongs on screen.

use dexnative::ui::menu::Menu;
use dexnative::ui::quad::Rect;
use dexnative::ui::text::TextPainter;
use dexnative::ui::titlebar::TitleBar;
use std::collections::HashMap;

const BUTTON: Rect = Rect {
    x: 972.0,
    y: 5.0,
    w: 88.0,
    h: 24.0,
};

fn rect(fields: &mut HashMap<usize, f32>, at: usize, [x, y, w, h]: [f32; 4]) {
    for (i, value) in [x, y, w, h].into_iter().enumerate() {
        fields.insert(at + i * 4, value);
    }
}

/// Layers as GPUI gives them: what lies over something is on a higher one.
const BAR: u32 = 2;
const OVER: u32 = 5;

fn observe(bar: &mut TitleBar, kind: u32, order: u32, fields: &HashMap<usize, f32>) {
    let field = |at| fields.get(&at).copied().unwrap_or(0.0);
    bar.observe(kind, field);
    bar.filed(kind, order, field);
}

/// The help button's icon as Discord paints it.
fn bar_button(bar: &mut TitleBar) {
    let mut fields = HashMap::new();
    rect(&mut fields, 0x30, [1078.0, 7.0, 18.0, 18.0]);
    observe(bar, 6, BAR, &fields);
}

/// A quad painted over the bar.
fn quad(bar: &mut TitleBar, bounds: [f32; 4], alpha: f32) {
    stacked(bar, OVER, bounds, alpha);
}

fn stacked(bar: &mut TitleBar, order: u32, bounds: [f32; 4], alpha: f32) {
    let mut fields = HashMap::from([(0x44, alpha)]);
    rect(&mut fields, 0x10, bounds);
    rect(&mut fields, 0x20, [0.0, 0.0, 1264.0, 751.0]);
    observe(bar, 3, order, &fields);
}

#[test]
fn a_frame_without_the_bar_s_buttons_has_no_title_bar() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    quad(&mut bar, [0.0, 0.0, 1264.0, 751.0], 1.0);
    // An icon of the page itself, far from the corner.
    let mut fields = HashMap::new();
    rect(&mut fields, 0x30, [44.0, 8.0, 16.0, 16.0]);
    observe(&mut bar, 6, BAR, &fields);

    assert!(!bar.shown());
    assert_eq!(bar.layer(), None);
}

#[test]
fn the_button_is_reachable_until_a_layer_lies_over_it() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    stacked(&mut bar, 1, [0.0, 0.0, 1264.0, 751.0], 1.0);
    bar_button(&mut bar);
    // Content below the bar, an invisible full-window quad and the bar's own
    // divider do not cover it.
    quad(&mut bar, [375.0, 32.0, 889.0, 719.0], 1.0);
    quad(&mut bar, [0.0, 0.0, 1264.0, 751.0], 0.0);
    quad(&mut bar, [1151.0, 6.0, 1.0, 20.0], 1.0);
    assert!(bar.reachable());

    // A dialog's dimming backdrop does, and the button stays drawn under it.
    quad(&mut bar, [0.0, 0.0, 1264.0, 751.0], 0.7);
    assert!(!bar.reachable());
    assert!(bar.shown());
    assert_eq!(bar.layer(), Some(BAR));
}

#[test]
fn a_hidden_button_cannot_be_clicked() {
    let mut menu = Menu::new(Vec::new());
    menu.set_viewport(1264.0, 751.0);
    let button = menu.button_rect();
    let (x, y) = (button.x + 1.0, button.y + 1.0);

    menu.set_title_bar(false);
    assert!(!menu.captures(x, y));
    menu.click(x, y);
    assert!(!menu.is_open());

    menu.set_title_bar(true);
    menu.click(x, y);
    assert!(menu.is_open());
    // Once open, the button keeps closing it.
    menu.set_title_bar(false);
    assert!(menu.captures(x, y));
}

#[test]
fn a_layer_over_part_of_the_button_takes_its_presses() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    bar_button(&mut bar);
    // A popover reaching a few pixels into the button, short of its middle.
    quad(&mut bar, [1046.0, 0.0, 200.0, 300.0], 1.0);

    assert!(!bar.reachable());
}

fn painted(menu: &Menu, text: &mut TextPainter) -> usize {
    let mut quads = Vec::new();
    menu.paint(text, &mut quads);
    quads.len()
}

fn painter() -> TextPainter {
    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf").unwrap();
    TextPainter::new(&font).unwrap()
}

#[test]
fn the_closed_button_is_painted_only_while_the_bar_shows() {
    let mut text = painter();
    let mut menu = Menu::new(Vec::new());
    menu.set_viewport(1264.0, 751.0);

    assert!(painted(&menu, &mut text) > 0);
    menu.set_title_bar(false);
    assert_eq!(painted(&menu, &mut text), 0);
}

#[test]
fn closing_the_menu_leaves_the_button_in_the_bar() {
    let mut text = painter();
    let mut menu = Menu::new(Vec::new());
    menu.set_viewport(1264.0, 751.0);
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    for _ in 0..30 {
        menu.tick(1.0 / 60.0);
    }
    menu.close();

    // Frame by frame as the overlay draws: the step, then the painting.
    let mut last = 0;
    for _ in 0..600 {
        let moving = menu.tick(1.0 / 60.0);
        last = painted(&menu, &mut text);
        if !moving {
            break;
        }
    }

    assert!(last > 0, "the last frame has no button");
}

#[test]
fn a_faint_wash_over_the_button_leaves_it_reachable() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    bar_button(&mut bar);
    // Seen live, at the alpha Discord uses for it.
    quad(&mut bar, [969.0, -8.0, 93.0, 40.0], 0.12);

    assert!(bar.reachable());
}

#[test]
fn a_layer_with_its_own_coordinates_leaves_the_button_reachable() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    bar_button(&mut bar);
    // Seen live in the chat of a voice channel: the mask starts above the
    // window.
    let mut fields = HashMap::from([(0x44, 1.0)]);
    rect(&mut fields, 0x10, [900.0, -111.0, 336.0, 263.0]);
    rect(&mut fields, 0x20, [902.0, -109.0, 330.0, 259.0]);
    observe(&mut bar, 3, OVER, &fields);

    assert!(bar.reachable());
}

#[test]
fn the_button_goes_above_what_the_bar_paints_under_it() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    // A background of the bar stacked higher than its buttons.
    stacked(&mut bar, OVER, [0.0, 0.0, 1264.0, 32.0], 1.0);
    bar_button(&mut bar);

    assert_eq!(bar.layer(), Some(OVER));
}

#[test]
fn other_icons_in_the_corner_are_not_the_bar_s() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    // Seen live over a full screen stream, where there is no title bar.
    let mut fields = HashMap::new();
    rect(&mut fields, 0x30, [1224.0, 12.0, 24.0, 24.0]);
    observe(&mut bar, 6, BAR, &fields);
    // The window's own, which Discord keeps above dialogs.
    rect(&mut fields, 0x30, [1242.0, 10.0, 12.0, 12.0]);
    observe(&mut bar, 6, OVER, &fields);

    assert!(!bar.shown());
}

#[test]
fn a_dialog_filed_after_the_frame_still_takes_the_presses() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    bar_button(&mut bar);
    // Seen live with the settings open: the backdrop is painted, and gets a
    // layer only later.
    let mut fields = HashMap::from([(0x44, 0.7)]);
    rect(&mut fields, 0x10, [0.0, 0.0, 1264.0, 751.0]);
    rect(&mut fields, 0x20, [0.0, 0.0, 1264.0, 751.0]);
    bar.observe(3, |at| fields.get(&at).copied().unwrap_or(0.0));

    assert!(!bar.reachable());
    assert_eq!(bar.layer(), Some(BAR));
}

#[test]
fn a_covered_button_is_painted_but_takes_no_press_until_the_menu_is_open() {
    let mut text = painter();
    let mut menu = Menu::new(Vec::new());
    menu.set_viewport(1264.0, 751.0);
    let button = menu.button_rect();
    let (x, y) = (button.x + 1.0, button.y + 1.0);

    menu.set_reachable(false);
    assert!(painted(&menu, &mut text) > 0);
    assert!(!menu.captures(x, y));
    menu.click(x, y);
    assert!(!menu.is_open());

    menu.set_reachable(true);
    assert!(menu.is_only_a_button());
    menu.click(x, y);
    menu.tick(1.0 / 60.0);
    assert!(!menu.is_only_a_button());
    // Open, the menu is on top of everything, button included.
    menu.set_reachable(false);
    assert!(menu.captures(x, y));

    menu.close();
    assert!(!menu.is_only_a_button(), "still fading out");
    for _ in 0..600 {
        menu.tick(1.0 / 60.0);
    }
    assert!(menu.is_only_a_button());
}

#[test]
fn the_button_keeps_as_far_from_inbox_as_inbox_is_from_help() {
    // Where Discord puts its inbox and help icons in a window this wide.
    let width = 1920.0;
    let (inbox, help) = (1734.0, 1770.0);

    let button = Menu::button_in(width);

    assert_eq!(inbox - (button.x + button.w), help - (inbox + 18.0));
}

#[test]
fn a_plugin_button_is_covered_by_what_lies_over_it_and_not_over_dexcord_s() {
    let items = Rect::new(140.0, 4.0, 60.0, 24.0);
    let mut bar = TitleBar::new(1264.0, BUTTON).with_items(items);
    let mut help = HashMap::new();
    rect(&mut help, 0x30, [1078.0, 7.0, 18.0, 18.0]);
    observe(&mut bar, 6, BAR, &help);
    assert!(bar.items_reachable());

    // A menu reaching up into the bar near the top left.
    quad(&mut bar, [100.0, 0.0, 200.0, 300.0], 1.0);
    assert!(!bar.items_reachable());
    assert!(bar.reachable());
}
