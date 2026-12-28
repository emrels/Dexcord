//! Plugins' style rules: what a scene may hold and what is written over a style.

use dexcore::scene::{PluginScene, Scene};
use dexnative::ui::rules::{Look, Rules, BACKGROUND, DISPLAY, DISPLAY_NONE, STYLE_SIZE};

fn rules(plugins: &[(&str, &str)]) -> Rules {
    let scenes: Vec<PluginScene> = plugins
        .iter()
        .map(|(plugin, json)| PluginScene {
            plugin: plugin.to_string(),
            panels: Vec::new(),
            styles: Scene::parse(json).unwrap().styles,
            slots: Vec::new(),
            menu: None,
        })
        .collect();
    Rules::new(&scenes)
}

/// A style as GPUI leaves it for an element with no background.
fn plain_style() -> [u8; STYLE_SIZE] {
    let mut style = [0xab; STYLE_SIZE];
    style[DISPLAY] = 1;
    style[BACKGROUND + 4..BACKGROUND + 8].copy_from_slice(&2u32.to_le_bytes());
    style
}

fn float(style: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(style[at..at + 4].try_into().unwrap())
}

#[test]
fn a_rule_that_cannot_be_applied_is_refused() {
    for json in [
        r##"{"styles":[{"target":{"element":"a"},"background":"red"}]}"##,
        r##"{"styles":[{"target":{"message":"abc"},"hidden":true}]}"##,
        r##"{"styles":[{"target":{"window":"a"},"hidden":true}]}"##,
        r##"{"styles":[{"target":{"element":"a"},"width":4}]}"##,
    ] {
        assert!(Scene::parse(json).is_err(), "{json}");
    }
    let many = vec![r#"{"target":{"element":"a"}}"#; 257].join(",");
    assert!(Scene::parse(&format!(r#"{{"styles":[{many}]}}"#)).is_err());
}

#[test]
fn rules_find_elements_by_name_and_messages_by_id() {
    let rules = rules(&[(
        "demo",
        r##"{"styles":[
            {"target":{"element":"nav-back"},"hidden":true},
            {"target":{"message":"1234567890123456789"},"background":"#ff0000"}
        ]}"##,
    )]);
    assert!(rules.look("nav-back", None).unwrap().hidden);
    assert!(rules.look("nav-forward", None).is_none());
    let message = rules.look("msg", Some(1_234_567_890_123_456_789)).unwrap();
    assert_eq!(message.background, Some([0.0, 1.0, 0.5, 1.0]));
    // Another message, and another element with the same number.
    assert!(rules.look("msg", Some(5)).is_none());
    assert!(rules
        .look("chat-item", Some(1_234_567_890_123_456_789))
        .is_none());
    assert!(!rules.is_empty());
    assert!(Rules::default().is_empty());
}

#[test]
fn where_two_plugins_set_the_same_thing_the_later_name_wins() {
    let red = r##"{"styles":[{"target":{"element":"a"},"background":"#ff0000","hidden":true}]}"##;
    let blue = r##"{"styles":[{"target":{"element":"a"},"background":"#0000ff"}]}"##;
    let look = rules(&[("zed", blue), ("alpha", red)])
        .look("a", None)
        .unwrap();
    assert!(look.hidden);
    let [hue, ..] = look.background.unwrap();
    assert!((hue - 2.0 / 3.0).abs() < 1e-6, "{hue}");
}

#[test]
fn only_what_a_rule_sets_is_written() {
    let mut style = plain_style();
    assert!(Look::default().apply(&mut style));
    assert_eq!(style, plain_style());

    let hidden = Look {
        hidden: true,
        background: None,
    };
    assert!(hidden.apply(&mut style));
    let mut expected = plain_style();
    expected[DISPLAY] = DISPLAY_NONE;
    assert_eq!(style, expected);

    let mut style = plain_style();
    let coloured = Look {
        hidden: false,
        background: Some([0.1, 0.2, 0.3, 0.4]),
    };
    assert!(coloured.apply(&mut style));
    // A solid colour in sRGB.
    assert_eq!(style[BACKGROUND..BACKGROUND + 8], [0; 8]);
    let colour: Vec<f32> = (0..4)
        .map(|i| float(&style, BACKGROUND + 8 + 4 * i))
        .collect();
    assert_eq!(colour, [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(style[..BACKGROUND], plain_style()[..BACKGROUND]);
    assert_eq!(
        style[BACKGROUND + 0x48..],
        plain_style()[BACKGROUND + 0x48..]
    );
}

#[test]
fn a_style_that_is_not_as_verified_is_left_alone() {
    let look = Look {
        hidden: true,
        background: Some([0.0; 4]),
    };
    for (at, value) in [(DISPLAY, 9), (BACKGROUND + 4, 7)] {
        let mut style = plain_style();
        style[at] = value;
        let before = style;
        assert!(!look.apply(&mut style));
        assert_eq!(style, before);
    }
}
