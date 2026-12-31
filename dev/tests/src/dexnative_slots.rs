//! Plugins' title bar items: what a scene may hold, where they lie in the room
//! and what a press lands on.

use crate::dexnative_menu::painter;
use dexcore::scene::{PluginScene, Scene, SlotPlace, UiEvent};
use dexnative::ui::name_tag;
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
fn what_the_pointer_is_on_is_known_to_be_its_plugins() {
    let mut slots = shown(r#"{"slots":[{"items":[{"type":"text","text":"Log out of Discord"}]}]}"#);
    let width = slots.width();
    slots.place(Some(Rect::new(600.0, 8.0, width, 16.0)));
    assert_eq!(slots.under_pointer(), None);
    // Text takes no press, and is named all the same.
    assert!(slots.pointer_moved(610.0, 16.0));
    let area = Rect::new(600.0, 4.0, width, 24.0);
    assert_eq!(slots.under_pointer(), Some(("demo", area)));
    assert!(!slots.pointer_moved(611.0, 16.0));
    // Under something of Discord's, such as a dialog, it is not on screen.
    slots.set_reachable(false);
    assert_eq!(slots.under_pointer(), None);
    slots.set_reachable(true);

    // The label stays in the window, under what is at its top and over what is
    // at its bottom.
    let (mut text, mut quads) = (painter(), Vec::new());
    name_tag::paint("demo", area, (1280.0, 720.0), &mut text, &mut quads);
    assert!(quads[0].bounds.y >= area.y + area.h);
    assert!(quads.len() > 1);
    let low = Rect::new(1270.0, 690.0, 10.0, 24.0);
    quads.clear();
    name_tag::paint("demo", low, (1280.0, 720.0), &mut text, &mut quads);
    let tag = quads[0].bounds;
    assert!(tag.y + tag.h <= low.y && tag.x + tag.w <= 1280.0, "{tag:?}");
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

#[test]
fn a_composer_slot_is_apart_from_the_title_bar_s() {
    let json = r#"{"slots":[{"place":"composer","items":[{"type":"button","id":1,"label":"Box"}]},
        {"items":[{"type":"button","id":2,"label":"Bar"}]}]}"#;
    let scene = Scene::parse(json).unwrap();
    let scenes = [PluginScene {
        plugin: "demo".to_string(),
        panels: Vec::new(),
        styles: Vec::new(),
        slots: scene.slots,
        menu: None,
    }];
    let mut composer = Slots::new(SlotPlace::Composer);
    composer.set_scenes(&scenes, &painter());
    composer.set_shown(true);
    let width = composer.width();
    // Two message boxes, as with a thread open beside its channel.
    composer.place_all([
        (Rect::new(600.0, 708.0, width, 18.0), true),
        (Rect::new(900.0, 708.0, width, 18.0), true),
    ]);
    for x in [610.0, 910.0] {
        let press = UiEvent {
            plugin: "demo".to_string(),
            panel: "composer".to_string(),
            button: "1".to_string(),
        };
        assert_eq!(composer.click(x, 705.0), Some(press), "{x}");
    }
    assert_eq!(composer.button("demo", 2), None);
    // A menu hangs from the box that was pressed.
    for x in [910.0, 610.0] {
        composer.pressed_at(x, 705.0);
        let at = composer.button("demo", 1).unwrap();
        assert!(at.contains(x, 705.0), "{x}: {at:?}");
    }
    // As high as Discord's own buttons there.
    assert_eq!(composer.button("demo", 1).unwrap().h, 32.0);

    let mut bar = Slots::default();
    bar.set_scenes(&scenes, &painter());
    bar.set_shown(true);
    bar.place(Some(Rect::new(600.0, 8.0, bar.width(), 16.0)));
    assert_eq!(bar.click(610.0, 16.0).unwrap().button, "2");

    assert!(Scene::parse(r#"{"slots":[{"place":"userPanel","items":[]}]}"#).is_err());
}

#[test]
fn a_covered_button_takes_no_press_and_does_not_light_up() {
    let mut slots = shown(BUTTON);
    let width = slots.width();
    slots.place(Some(Rect::new(600.0, 8.0, width, 16.0)));
    let (mut text, mut plain, mut lit, mut covered) =
        (painter(), Vec::new(), Vec::new(), Vec::new());
    slots.paint(&mut text, &mut plain);
    slots.pointer_moved(610.0, 16.0);
    slots.paint(&mut text, &mut lit);
    assert_ne!(lit[0].background, plain[0].background);

    slots.set_reachable(false);
    slots.paint(&mut text, &mut covered);
    assert_eq!(covered[0].background, plain[0].background);
    assert_eq!(slots.click(610.0, 16.0), None);
    // The menu still knows where the button is.
    assert!(slots.button("demo", 7).is_some());
}

#[test]
fn a_title_bar_slot_is_written_as_an_older_host_reads_it() {
    let scene =
        Scene::parse(r#"{"slots":[{"items":[]},{"place":"composer","items":[]}]}"#).unwrap();
    assert_eq!(
        serde_json::to_string(&scene.slots).unwrap(),
        r#"[{"items":[]},{"place":"composer","items":[]}]"#
    );
}
