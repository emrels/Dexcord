//! When the Dexcord button belongs on screen.

use dexnative::ui::menu::Menu;
use dexnative::ui::quad::Rect;
use dexnative::ui::text::TextPainter;
use dexnative::ui::titlebar::TitleBar;
use std::collections::HashMap;

const BUTTON: Rect = Rect {
    x: 986.0,
    y: 5.0,
    w: 88.0,
    h: 24.0,
};

fn rect(fields: &mut HashMap<usize, f32>, at: usize, [x, y, w, h]: [f32; 4]) {
    for (i, value) in [x, y, w, h].into_iter().enumerate() {
        fields.insert(at + i * 4, value);
    }
}

fn observe(bar: &mut TitleBar, kind: u32, fields: &HashMap<usize, f32>) -> bool {
    bar.observe(kind, |at| fields.get(&at).copied().unwrap_or(0.0))
}

/// The close button's icon as Discord paints it.
fn window_button(bar: &mut TitleBar) -> bool {
    let mut fields = HashMap::new();
    rect(&mut fields, 0x30, [1242.0, 10.0, 12.0, 12.0]);
    observe(bar, 6, &fields)
}

fn quad(bar: &mut TitleBar, bounds: [f32; 4], alpha: f32) {
    let mut fields = HashMap::from([(0x44, alpha)]);
    rect(&mut fields, 0x10, bounds);
    rect(&mut fields, 0x20, [0.0, 0.0, 1264.0, 751.0]);
    observe(bar, 3, &fields);
}

#[test]
fn a_frame_without_window_buttons_has_no_title_bar() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    quad(&mut bar, [0.0, 0.0, 1264.0, 751.0], 1.0);
    // An icon of the page itself, far from the corner.
    let mut fields = HashMap::new();
    rect(&mut fields, 0x30, [44.0, 8.0, 16.0, 16.0]);
    observe(&mut bar, 6, &fields);

    assert!(!bar.shown());
}

#[test]
fn the_bar_shows_until_a_layer_is_painted_over_it() {
    let mut bar = TitleBar::new(1264.0, BUTTON);
    quad(&mut bar, [0.0, 0.0, 1264.0, 751.0], 1.0);
    // The button goes into the bar once, after its first window button.
    assert!(window_button(&mut bar));
    assert!(!window_button(&mut bar));
    // Content below the bar, an invisible full-window quad and the bar's own
    // divider do not cover it.
    quad(&mut bar, [375.0, 32.0, 889.0, 719.0], 1.0);
    quad(&mut bar, [0.0, 0.0, 1264.0, 751.0], 0.0);
    quad(&mut bar, [1151.0, 6.0, 1.0, 20.0], 1.0);
    assert!(bar.shown());

    // A dialog's dimming backdrop does.
    quad(&mut bar, [0.0, 0.0, 1264.0, 751.0], 0.7);
    assert!(!bar.shown());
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
fn closing_the_menu_leaves_the_button_in_the_bar() {
    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf").unwrap();
    let mut text = TextPainter::new(&font).unwrap();
    let mut menu = Menu::new(Vec::new());
    menu.set_viewport(1264.0, 751.0);
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    for _ in 0..30 {
        menu.tick(1.0 / 60.0);
    }
    menu.close();

    // Frame by frame as the overlay draws: the bar first, then the step.
    let mut bar = Vec::new();
    for _ in 0..600 {
        bar.clear();
        menu.paint_in_bar(&mut text, &mut bar);
        if !menu.tick(1.0 / 60.0) {
            break;
        }
    }

    assert!(!bar.is_empty(), "the last frame has no button");
}
