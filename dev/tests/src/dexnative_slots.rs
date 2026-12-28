//! Plugins' title bar items: what a scene may hold, where they lie in the room
//! and what a press lands on.

use crate::dexnative_menu::painter;
use dexcore::scene::{PluginScene, Scene, UiEvent};
use dexnative::ui::quad::Rect;
use dexnative::ui::slots::Slots;

fn shown(json: &str) -> Slots {
    let scene = Scene::parse(json).unwrap();
    let mut slots = Slots::default();
    let scenes = [PluginScene {
        plugin: "demo".to_string(),
        panels: Vec::new(),
        styles: Vec::new(),
        slots: scene.slots,
        menu: None,
    }];
    slots.set_scenes(&scenes, &painter());
    slots.set_shown(true);
    slots
}

const BUTTON: &str = r#"{"slots":[{"items":[{"type":"button","id":7,"label":"Hi"}]}]}"#;

#[test]
fn a_slot_button_is_pressed_where_the_layout_made_room() {
    let mut slots = shown(BUTTON);
    let width = slots.width();
    assert!((24.0..80.0).contains(&width), "{width}");
    // Nothing is pressed before Discord has made the room.
    assert_eq!(slots.click(610.0, 16.0), None);

    slots.place(Some(Rect::new(600.0, 8.0, width, 16.0)));
    assert_eq!(slots.area(), Rect::new(600.0, 4.0, width, 24.0));
    let press = UiEvent {
        plugin: "demo".to_string(),
        panel: "titleBar".to_string(),
        button: "7".to_string(),
    };
    assert_eq!(slots.click(610.0, 16.0), Some(press));
    assert_eq!(slots.click(599.0, 16.0), None);

    let (mut text, mut quads) = (painter(), Vec::new());
    slots.paint(&mut text, &mut quads);
    // The button stands 24 high about the middle of the room.
    assert_eq!(quads[0].bounds, Rect::new(600.0, 4.0, width, 24.0));

    slots.set_shown(false);
    assert_eq!(slots.click(610.0, 16.0), None);
    slots.set_shown(true);
    // A bar laid out without the room.
    slots.place(None);
    assert_eq!(slots.click(610.0, 16.0), None);
}

#[test]
fn text_takes_no_press_and_nothing_reaches_out_of_the_room() {
    let mut slots = shown(
        r#"{"slots":[{"items":[{"type":"text","text":"ok"},{"type":"button","id":1,"label":"Second"}]}]}"#,
    );
    let width = slots.width();
    slots.place(Some(Rect::new(600.0, 8.0, width, 16.0)));
    assert_eq!(slots.click(601.0, 16.0), None);
    assert!(slots.click(600.0 + width - 2.0, 16.0).is_some());
    // The room of an older frame, too narrow for the button.
    slots.place(Some(Rect::new(600.0, 8.0, 30.0, 16.0)));
    assert_eq!(slots.click(625.0, 16.0), None);
}

#[test]
fn a_slot_cannot_crowd_the_title_bar() {
    let item = r#"{"type":"text","text":"wwwwwwwwwwwwwwwwwwww"}"#;
    let items = vec![item; 8].join(",");
    let slots = shown(&format!(r#"{{"slots":[{{"items":[{items}]}}]}}"#));
    assert!(slots.width() > 0.0 && slots.width() <= 320.0);

    let nine = vec![item; 9].join(",");
    let five = vec![r#"{"items":[]}"#; 5].join(",");
    let long = "x".repeat(33);
    for json in [
        format!(r#"{{"slots":[{{"items":[{nine}]}}]}}"#),
        format!(r#"{{"slots":[{five}]}}"#),
        format!(r#"{{"slots":[{{"items":[{{"type":"text","text":"{long}"}}]}}]}}"#),
    ] {
        assert!(Scene::parse(&json).is_err(), "{json}");
    }
}
