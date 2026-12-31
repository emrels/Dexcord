//! The menu's page about one plugin.

use crate::dexnative_menu::{menu_of, painter, plugin, run};
use dexnative::ui::about_page::Details;
use dexnative::ui::menu::{Menu, MenuAction};
use dexnative::ui::quad::Rect;

fn details(description: &str) -> Details {
    from("C:\\plugins\\keeper", description)
}

fn from(source: &str, description: &str) -> Details {
    Details::new(
        "keeper",
        &[
            ("Changed", "no".into()),
            ("Runs", "the script main.js".into()),
            ("Installed", format!("2026-12-31 from {source}")),
        ],
        &[
            ("Version", "1.2.0".into()),
            ("Description", description.into()),
        ],
        &painter(),
    )
}

/// The widest a value may be, beside its name.
const VALUE_WIDE: f32 = 332.0;

fn assert_values_fit(page: &Details) {
    let ruler = painter();
    for line in page.lines() {
        assert!(ruler.width(&line.text, 12.0) <= VALUE_WIDE, "{line:?}");
    }
}

/// The text of the field `label`, its lines put together.
fn value(page: &Details, label: &str) -> String {
    let lines = page.lines().iter();
    let from = lines.skip_while(|line| line.label != label);
    (from.enumerate())
        .take_while(|(at, line)| *at == 0 || line.label.is_empty() && !line.text.is_empty())
        .map(|(_, line)| line.text.as_str())
        .collect()
}

/// An open menu whose only plugin has nothing but the page about it.
fn menu(description: &str) -> Menu {
    let mut row = plugin("keeper", "Keeps messages", true);
    row.details = details(description);
    let mut menu = menu_of(vec![row]);
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    run(&mut menu, 2.0);
    menu
}

fn press(menu: &mut Menu, area: Rect) -> Option<MenuAction> {
    let (x, y) = (area.x + 2.0, area.y + 2.0);
    let fit = menu.fit();
    let action = menu.click(x * fit, y * fit);
    run(menu, 0.5);
    action
}

fn open_about(menu: &mut Menu) {
    let options = menu.options_rect(0);
    assert_eq!(press(menu, options), None);
    assert!(!menu.showing_about());
    let about = menu.about_button_rect();
    assert!(menu.clickable(about.x + 2.0, about.y + 2.0));
    assert_eq!(press(menu, about), None);
}

#[test]
fn the_page_about_a_plugin_opens_from_its_own_and_goes_back_there() {
    let mut menu = menu("Keeps deleted messages");
    open_about(&mut menu);
    assert!(menu.showing_about());

    let back = menu.back_rect();
    assert_eq!(press(&mut menu, back), None);
    assert!(!menu.showing_about());
    assert_eq!(menu.page(), Some(0));

    open_about(&mut menu);
    menu.escape();
    assert!(!menu.showing_about());
    assert_eq!(menu.page(), Some(0));
    menu.escape();
    assert_eq!(menu.page(), None);
    assert!(menu.is_open());
}

#[test]
fn closing_the_menu_leaves_the_page() {
    let mut menu = menu("Keeps deleted messages");
    open_about(&mut menu);
    menu.close();
    run(&mut menu, 2.0);
    let button = menu.button_rect();
    menu.click(button.x + 1.0, button.y + 1.0);
    assert!(!menu.showing_about());
    assert_eq!(menu.page(), None);
}

#[test]
fn what_dexcord_knows_comes_first_and_a_value_keeps_to_its_column() {
    // A claim that reads as a heading is still a value of its field.
    let page = details("First\nWhat Dexcord knows\nChanged no");
    let lines = page.lines();

    assert_eq!(lines[0].label, "What Dexcord knows");
    assert_eq!(lines[0].text, "");
    let headings: Vec<_> = (lines.iter())
        .filter(|line| line.text.is_empty() && !line.label.is_empty())
        .map(|line| line.label.as_str())
        .collect();
    assert_eq!(
        headings,
        [
            "What Dexcord knows",
            "What the plugin says of itself, unchecked"
        ]
    );
    let claimed = (lines.iter())
        .find(|line| line.text == "What Dexcord knows")
        .unwrap();
    assert_eq!(claimed.label, "");
}

#[test]
fn wide_text_is_wrapped_and_none_of_it_lost() {
    for letters in ["M", "W", "\u{6f22}"] {
        let long = letters.repeat(200);
        let page = details(&long);

        assert_values_fit(&page);
        assert_eq!(value(&page, "Description"), long);
    }
}

#[test]
fn a_long_address_leaves_room_for_the_rest() {
    let page = from(&"a".repeat(2000), "Keeps deleted messages");

    assert_values_fit(&page);
    assert!(value(&page, "Installed").ends_with("..."));
    assert_eq!(value(&page, "Changed"), "no");
    assert_eq!(value(&page, "Description"), "Keeps deleted messages");
}

#[test]
fn a_long_page_is_cut_and_says_where_the_rest_is() {
    let long = "word ".repeat(1600);
    let page = details(&long);

    assert_eq!(page.lines().len(), 20);
    assert_values_fit(&page);
    // Across the page, where no plugin's text ever stands.
    let end = page.lines().last().unwrap();
    assert_eq!(end.label, "The rest: dexcli plugin info keeper");
    assert_eq!(end.text, "");
}

#[test]
fn the_menu_is_longer_only_while_the_page_shows() {
    let long = "word ".repeat(1600);
    let mut short = menu("Short");
    let mut menu = menu(&long);
    let list = menu.panel_rect();
    assert_eq!(list, short.panel_rect());

    open_about(&mut menu);
    open_about(&mut short);
    let about = menu.panel_rect();
    assert!(about.h > list.h && about.h < 500.0);
    // Its back button stays where the other pages have it.
    assert_eq!((about.x, about.y), (list.x, list.y));

    menu.set_viewport(1280.0, 720.0);
    assert!((menu.fit() - 1.0).abs() < f32::EPSILON);
    let about = menu.panel_rect();
    assert!(about.y >= 40.0 && about.y + about.h <= 720.0);
    let mut quads = Vec::new();
    menu.paint(&mut painter(), &mut quads);
    assert!(quads.len() > 100);

    menu.escape();
    assert!(menu.panel_rect().h < 400.0);
}
