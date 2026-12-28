//! A plugin's menu: where it lies, what a press lands on and which one shows.

use crate::dexnative_menu::painter;
use dexcore::scene::{PluginScene, Scene, UiEvent};
use dexnative::ui::popup::Popups;
use dexnative::ui::quad::Rect;

const VIEW: (f32, f32) = (1000.0, 700.0);
const BUTTON: Rect = Rect::new(150.0, 4.0, 60.0, 24.0);
const CONTENT: &str = r#"{"type":"column","gap":4,"children":[
    {"type":"toggle","id":3,"label":"Hide","on":true},
    {"type":"divider"},
    {"type":"row","children":[{"type":"text","text":"a"},{"type":"button","id":4,"label":"Go"}]}]}"#;

fn scene(plugin: &str, menu: Option<(u64, &str)>) -> PluginScene {
    let json = match menu {
        Some((opened, content)) => {
            format!(r#"{{"menu":{{"opened":{opened},"anchor":1,"content":{content}}}}}"#)
        }
        None => "{}".to_string(),
    };
    PluginScene {
        plugin: plugin.to_string(),
        panels: Vec::new(),
        styles: Vec::new(),
        slots: Vec::new(),
        menu: Scene::parse(&json).unwrap().menu,
    }
}

fn event(plugin: &str, panel: &str, button: &str) -> UiEvent {
    UiEvent {
        plugin: plugin.to_string(),
        panel: panel.to_string(),
        button: button.to_string(),
    }
}

/// The user presses the button `scene`'s menus hang from.
fn ask(menus: &mut Popups, plugin: &str) {
    menus.pressed(&event(plugin, "titleBar", "1"));
}

/// Where a press lands on `id`, searching the window.
fn find(menus: &Popups, id: &str) -> Option<(f32, f32)> {
    (0..700)
        .flat_map(|y| (0..1000).map(move |x| (x as f32, y as f32)))
        .find(|(x, y)| menus.click(*x, *y).is_some_and(|hit| hit.button == id))
}

#[test]
fn a_menu_hangs_under_its_button_and_takes_presses() {
    let mut menus = Popups::default();
    ask(&mut menus, "demo");
    assert!(menus
        .set_scenes(&[scene("demo", Some((1, CONTENT)))])
        .is_empty());
    assert_eq!(menus.anchor(), Some(("demo", 1)));
    // Nothing shows before its button was seen.
    menus.arrange(None, VIEW, &painter());
    assert!(!menus.is_open());

    menus.arrange(Some(BUTTON), VIEW, &painter());
    assert!(menus.is_open());
    assert!(menus.captures(155.0, 40.0));
    assert!(!menus.captures(155.0, 20.0));
    assert!(!menus.captures(100.0, 40.0));

    let toggle = find(&menus, "3").expect("the toggle");
    let button = find(&menus, "4").expect("the button");
    assert!(button.1 > toggle.1);
    assert_eq!(
        menus.click(toggle.0, toggle.1),
        Some(event("demo", "menu", "3"))
    );

    let (mut text, mut quads) = (painter(), Vec::new());
    menus.paint(&mut text, &mut quads);
    assert!(quads.len() > 5);

    // It stays when its button is out of sight for a moment.
    menus.arrange(None, VIEW, &painter());
    assert!(menus.is_open());
}

#[test]
fn one_menu_is_open_and_a_closed_one_stays_closed() {
    let mut menus = Popups::default();
    let first = scene("first", Some((1, CONTENT)));
    ask(&mut menus, "first");
    menus.set_scenes(std::slice::from_ref(&first));
    menus.arrange(Some(BUTTON), VIEW, &painter());

    // The user closes it; the plugin has not heard yet.
    assert_eq!(menus.dismiss(), Some(event("first", "menuClosed", "1")));
    assert!(menus.set_scenes(std::slice::from_ref(&first)).is_empty());
    assert!(menus.anchor().is_none());

    // Opened again, then another plugin opens one.
    let first = scene("first", Some((2, CONTENT)));
    ask(&mut menus, "first");
    menus.set_scenes(std::slice::from_ref(&first));
    assert_eq!(menus.anchor(), Some(("first", 1)));
    let both = [first, scene("second", Some((1, CONTENT)))];
    ask(&mut menus, "second");
    assert_eq!(menus.set_scenes(&both), [event("first", "menuClosed", "2")]);
    assert_eq!(menus.anchor(), Some(("second", 1)));

    // Its plugin closes it, or stops.
    menus.set_scenes(&[scene("second", None)]);
    assert!(menus.anchor().is_none());
}

#[test]
fn a_menu_stays_in_the_window() {
    let mut menus = Popups::default();
    let rows = vec![r#"{"type":"text","text":"row"}"#; 60].join(",");
    let long = format!(r#"{{"type":"column","children":[{rows}]}}"#);
    ask(&mut menus, "demo");
    menus.set_scenes(&[scene("demo", Some((1, &long)))]);
    menus.arrange(Some(Rect::new(980.0, 4.0, 20.0, 24.0)), VIEW, &painter());
    assert!(menus.captures(980.0, 40.0));
    assert!(!menus.captures(999.0, 40.0));
    assert!(!menus.captures(980.0, 699.5));
}

#[test]
fn a_menu_too_large_or_deep_is_refused() {
    let nodes = vec![r#"{"type":"divider"}"#; 64].join(",");
    let deep = r#"{"type":"row","children":["#.repeat(5) + &"]}".repeat(5);
    for content in [
        format!(r#"{{"type":"column","children":[{nodes}]}}"#),
        deep,
        r#"{"type":"column","gap":100,"children":[]}"#.to_string(),
        format!(r#"{{"type":"text","text":"{}"}}"#, "x".repeat(101)),
        r#"{"type":"input","value":""}"#.to_string(),
    ] {
        let json = format!(r#"{{"menu":{{"opened":1,"anchor":1,"content":{content}}}}}"#);
        assert!(Scene::parse(&json).is_err(), "{content}");
    }
}

#[test]
fn a_plugin_cannot_open_a_menu_the_user_did_not_ask_for() {
    let mut menus = Popups::default();
    let open = |opened| [scene("demo", Some((opened, CONTENT)))];
    // Out of nowhere, after another plugin's button, or another of its own.
    menus.set_scenes(&open(1));
    ask(&mut menus, "other");
    menus.set_scenes(&open(2));
    menus.pressed(&event("demo", "titleBar", "2"));
    menus.set_scenes(&open(3));
    assert!(menus.anchor().is_none());

    // One press opens one menu: closed, it cannot bring itself back.
    ask(&mut menus, "demo");
    menus.set_scenes(&open(4));
    assert!(menus.anchor().is_some());
    menus.dismiss();
    assert!(menus.set_scenes(&open(5)).is_empty());
    assert!(menus.anchor().is_none());
}

#[test]
fn a_long_row_is_not_drawn_beyond_the_menu() {
    let mut menus = Popups::default();
    let text = format!(r#"{{"type":"text","text":"{}"}}"#, "w".repeat(100));
    let many = vec![text; 60].join(",");
    let row = format!(r#"{{"type":"row","children":[{many}]}}"#);
    ask(&mut menus, "demo");
    menus.set_scenes(&[scene("demo", Some((1, &row)))]);
    menus.arrange(Some(BUTTON), VIEW, &painter());
    let (mut text, mut quads) = (painter(), Vec::new());
    menus.paint(&mut text, &mut quads);
    assert!(quads.len() < 5_000, "{}", quads.len());
}

#[test]
fn a_menu_of_a_button_at_the_message_box_opens_above_it() {
    let mut menus = Popups::default();
    menus.pressed(&event("demo", "composer", "1"));
    menus.set_scenes(&[scene("demo", Some((1, CONTENT)))]);
    let button = Rect::new(900.0, 650.0, 40.0, 32.0);
    menus.arrange(Some(button), VIEW, &painter());
    assert!(menus.is_open());
    assert!(!menus.captures(910.0, 660.0), "not over its button");
    assert!(menus.captures(910.0, 640.0));
}
