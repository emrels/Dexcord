//! The menu's page of one plugin's settings.

use dexnative::ui::menu::{Menu, MenuAction, PluginRow};
use dexnative::ui::quad::Rect;
use dexnative::ui::settings_page::{Control, Setting, SettingValue};

fn setting(key: &str, control: Control) -> Setting {
    Setting {
        key: key.into(),
        label: key.into(),
        control,
    }
}

fn plugin(name: &str, settings: Vec<Setting>) -> PluginRow {
    PluginRow {
        name: name.into(),
        description: "Test".into(),
        enabled: true,
        settings,
        locked: false,
        access: None,
        details: Default::default(),
    }
}

/// An open menu whose first plugin has one setting of every kind.
fn menu() -> Menu {
    let settings = vec![
        setting("flag", Control::Toggle(true)),
        setting(
            "mode",
            Control::Choice {
                options: vec!["a".into(), "b".into()],
                selected: 1,
            },
        ),
        setting(
            "limit",
            Control::Number {
                value: 2,
                min: 1,
                max: 3,
            },
        ),
        setting("note", Control::Fixed("text".into())),
    ];
    let mut menu = Menu::new(vec![
        plugin("first", settings),
        plugin("second", Vec::new()),
    ]);
    menu.set_viewport(1920.0, 1080.0);
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    for _ in 0..120 {
        menu.tick(1.0 / 60.0);
    }
    menu
}

fn open_settings(menu: &mut Menu) {
    let options = menu.options_rect(0);
    assert_eq!(menu.click(options.x + 2.0, options.y + 2.0), None);
}

fn press(menu: &mut Menu, index: usize) -> Option<MenuAction> {
    let row = menu.setting_rect(index);
    menu.click(row.x + 20.0, row.y + 20.0)
}

fn changed(key: &str, value: SettingValue) -> Option<MenuAction> {
    Some(MenuAction::SetSetting {
        plugin: "first".into(),
        key: key.into(),
        value,
    })
}

#[test]
fn options_open_the_page_without_switching_the_plugin() {
    let mut menu = menu();

    open_settings(&mut menu);

    assert_eq!(menu.page(), Some(0));
}

#[test]
fn a_plugin_without_settings_has_no_options_button() {
    let mut menu = menu();
    let options = menu.options_rect(1);

    let action = menu.click(options.x + 2.0, options.y + 2.0);

    assert!(matches!(action, Some(MenuAction::SetEnabled { .. })));
    assert_eq!(menu.page(), None);
}

#[test]
fn switches_and_choices_change_where_they_are_clicked() {
    let mut menu = menu();
    open_settings(&mut menu);

    assert_eq!(
        press(&mut menu, 0),
        changed("flag", SettingValue::Toggle(false))
    );
    assert_eq!(
        press(&mut menu, 1),
        changed("mode", SettingValue::Choice(0))
    );
    assert_eq!(
        press(&mut menu, 1),
        changed("mode", SettingValue::Choice(1))
    );
    assert_eq!(press(&mut menu, 3), None);
}

#[test]
fn numbers_step_within_their_bounds() {
    let mut menu = menu();
    open_settings(&mut menu);
    let plus = menu.plus_rect(2);
    let minus = menu.minus_rect(2);

    let up = menu.click(plus.x + 2.0, plus.y + 2.0);
    let past = menu.click(plus.x + 2.0, plus.y + 2.0);
    let down = menu.click(minus.x + 2.0, minus.y + 2.0);

    assert_eq!(up, changed("limit", SettingValue::Number(3)));
    assert_eq!(past, None);
    assert_eq!(down, changed("limit", SettingValue::Number(2)));
    assert_eq!(press(&mut menu, 2), None);
}

#[test]
fn escape_leaves_the_page_before_it_closes_the_menu() {
    let mut menu = menu();
    open_settings(&mut menu);

    menu.escape();
    assert_eq!(menu.page(), None);
    assert!(menu.is_open());

    menu.escape();
    assert!(!menu.is_open());
}

#[test]
fn back_returns_to_the_list_and_reopening_starts_there() {
    let mut menu = menu();
    open_settings(&mut menu);
    let panel = menu.panel_rect();
    let back = menu.back_rect();

    menu.click(back.x + 2.0, back.y + 2.0);
    assert_eq!(menu.page(), None);
    assert_eq!(menu.panel_rect(), panel);

    open_settings(&mut menu);
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    menu.click(button.x + 1.0, button.y + 1.0);
    assert_eq!(menu.page(), None);
}

#[test]
fn a_low_window_shrinks_the_panel_and_keeps_it_usable() {
    let mut menu = menu();
    assert_eq!(menu.fit(), 1.0);
    menu.set_viewport(960.0, 300.0);
    let fit = menu.fit();
    let panel = menu.panel_rect();

    assert!(fit < 1.0);
    assert!((panel.y + panel.h) * fit <= 300.0);
    let options = menu.options_rect(0);
    menu.click((options.x + 2.0) * fit, (options.y + 2.0) * fit);
    assert_eq!(menu.page(), Some(0));
}

#[test]
fn the_pointer_marks_only_controls_that_change_something() {
    let mut menu = menu();
    open_settings(&mut menu);
    let clickable = |menu: &Menu, area: Rect| menu.clickable(area.x + 2.0, area.y + 2.0);

    assert!(clickable(&menu, menu.setting_rect(0)));
    assert!(clickable(&menu, menu.minus_rect(2)));
    assert!(clickable(&menu, menu.plus_rect(2)));
    // A value shown only, and the rest of a number's row.
    assert!(!clickable(&menu, menu.setting_rect(3)));
    assert!(!clickable(&menu, menu.setting_rect(2)));

    let plus = menu.plus_rect(2);
    menu.click(plus.x + 2.0, plus.y + 2.0);
    // At its largest, only the way down is left.
    assert!(!clickable(&menu, menu.plus_rect(2)));
    assert!(clickable(&menu, menu.minus_rect(2)));
}
