//! The question about a plugin's permissions: what it takes to say yes.

use crate::dexnative_menu::{menu, menu_of, open, paint, painter, plugin, run, HEIGHT, WIDTH};
use dexnative::ui::consent::{Asked, ConsentRequest};
use dexnative::ui::menu::{Menu, MenuAction, TITLE_BAR};
use dexnative::ui::quad::Rect;

fn asked(name: &str, optional: bool, sensitive: bool) -> Asked {
    Asked {
        name: name.into(),
        tells: format!("It can {name}."),
        reason: "A reason".into(),
        optional,
        on: false,
        sensitive,
        needs: None,
        added: false,
    }
}

fn request(plugin: &str, asked: Vec<Asked>) -> ConsentRequest {
    ConsentRequest {
        plugin: plugin.into(),
        asked,
        warnings: Vec::new(),
    }
}

fn asking(requests: Vec<ConsentRequest>) -> Menu {
    let mut menu = menu();
    menu.ask(requests);
    menu
}

/// Press the middle of a part of the sheet.
fn press(menu: &mut Menu, part: Rect) -> Option<MenuAction> {
    let fit = menu.consent().sheet((WIDTH, HEIGHT)).unwrap().fit;
    menu.click((part.x + part.w / 2.0) * fit, (part.y + part.h / 2.0) * fit)
}

fn allow(menu: &mut Menu) -> Option<MenuAction> {
    let part = menu.consent().sheet((WIDTH, HEIGHT)).unwrap().allow;
    press(menu, part)
}

fn allowed(plugin: &str, granted: &[&str]) -> Option<MenuAction> {
    Some(MenuAction::Allow {
        plugin: plugin.into(),
        granted: granted.iter().map(|name| name.to_string()).collect(),
    })
}

#[test]
fn nothing_else_takes_input_while_a_question_waits() {
    let mut menu = asking(vec![request("p", vec![asked("appearance", false, false)])]);
    assert!(menu.is_modal() && !menu.is_open() && !menu.is_only_a_button());
    assert!(menu.captures(5.0, TITLE_BAR + 1.0));
    assert!(menu.captures(WIDTH - 5.0, HEIGHT - 5.0));
    assert!(menu.takes_key(0x100, 0x41));
    // Neither a press outside nor one on the Dexcord button answers or opens.
    assert_eq!(menu.click(5.0, HEIGHT - 5.0), None);
    let button = menu.button_rect();
    assert_eq!(menu.click(button.x + 1.0, button.y + 1.0), None);
    assert!(!menu.is_open() && menu.consent().asking().is_some());
}

#[test]
fn a_press_already_on_its_way_allows_nothing() {
    let mut menu = asking(vec![request("p", vec![asked("appearance", false, false)])]);
    assert_eq!(allow(&mut menu), None);
    run(&mut menu, 1.0);
    assert_eq!(allow(&mut menu), allowed("p", &["appearance"]));
    assert!(!menu.is_modal());
}

#[test]
fn a_sensitive_permission_takes_the_wait_and_the_tick() {
    let request = request("p", vec![asked("outgoing", false, true)]);
    let mut menu = asking(vec![request]);
    run(&mut menu, 4.0);
    let tick = menu.consent().sheet((WIDTH, HEIGHT)).unwrap().tick.unwrap();
    assert_eq!(press(&mut menu, tick), None);
    assert_eq!(allow(&mut menu), None, "too soon");
    run(&mut menu, 1.1);
    press(&mut menu, tick);
    assert_eq!(allow(&mut menu), None, "not ticked");
    press(&mut menu, tick);
    assert_eq!(allow(&mut menu), allowed("p", &["outgoing"]));
}

#[test]
fn a_no_takes_only_the_moment_that_keeps_a_stray_press_out() {
    let mut menu = asking(vec![request("p", vec![asked("outgoing", false, true)])]);
    let refuse = menu.consent().sheet((WIDTH, HEIGHT)).unwrap().refuse;
    assert_eq!(press(&mut menu, refuse), None);
    run(&mut menu, 1.0);
    assert_eq!(
        press(&mut menu, refuse),
        Some(MenuAction::Refuse { plugin: "p".into() })
    );
}

#[test]
fn an_optional_one_is_off_and_switching_a_sensitive_one_on_starts_the_wait() {
    let request = request(
        "p",
        vec![
            asked("appearance", false, false),
            asked("messages.read", true, true),
        ],
    );
    let mut menu = asking(vec![request]);
    run(&mut menu, 1.0);
    assert!(menu.consent().can_allow(), "nothing sensitive is on");
    let (_, switch) = menu.consent().sheet((WIDTH, HEIGHT)).unwrap().blocks[1];
    press(&mut menu, switch.unwrap());
    assert!(menu.consent().sensitive() && !menu.consent().can_allow());
    assert!(menu.consent().wait_left() > 4.9);
    press(&mut menu, switch.unwrap());
    run(&mut menu, 1.0);
    assert_eq!(allow(&mut menu), allowed("p", &["appearance"]));
}

#[test]
fn questions_wait_their_turn_and_one_put_off_stays_off() {
    let first = request("first", vec![asked("appearance", false, false)]);
    let second = request("second", vec![asked("storage", false, false)]);
    let mut menu = asking(vec![first.clone(), second.clone()]);
    run(&mut menu, 1.0);
    // The same list again, as after another file changed: the wait goes on.
    menu.ask(vec![first.clone(), second.clone()]);
    assert!(menu.consent().can_allow());

    menu.escape();
    assert_eq!(menu.consent().asking(), Some(&second));
    assert!(!menu.consent().can_allow(), "a new question, a new wait");
    menu.ask(vec![first.clone(), second]);
    assert_eq!(menu.consent().asking().unwrap().plugin, "second");
    // One whose answer came from elsewhere goes away.
    menu.ask(Vec::new());
    assert!(!menu.is_modal());
}

#[test]
fn the_question_is_painted_over_everything_else() {
    let mut text = painter();
    let mut menu = menu();
    let closed = paint(&menu, &mut text).len();
    menu.ask(vec![request("p", vec![asked("appearance", false, false)])]);
    let quads = paint(&menu, &mut text);
    assert!(quads.len() > closed + 10);
    // The shade of the whole window comes after the button's own quads.
    let whole = quads
        .iter()
        .position(|quad| quad.bounds.w == WIDTH && quad.bounds.h == HEIGHT);
    assert!(whole.is_some_and(|at| at >= closed));
}

#[test]
fn a_long_word_stays_inside_the_card() {
    let mut long = asked("appearance", false, false);
    long.reason = "x".repeat(200);
    let menu = asking(vec![request("p", vec![long])]);
    let sheet = menu.consent().sheet((WIDTH, HEIGHT)).unwrap();
    let (block, _) = sheet.blocks[0];
    assert!(block.y + block.h < sheet.refuse.y);
    assert!(block.h > 80.0, "the reason is on several lines");
}

/// A menu open on one plugin that reads messages and may also store.
fn with_access(locked: bool) -> Menu {
    let mut row = plugin("keeper", "Keeps", !locked);
    row.locked = locked;
    row.access = Some(request(
        "keeper",
        vec![
            asked("messages.read", false, true),
            asked("interface", true, false),
            asked("messages.keep", true, true),
        ],
    ));
    let mut menu = menu_of(vec![row, plugin("plain", "Asks nothing", true)]);
    open(&mut menu);
    menu
}

/// Press the middle of a part of the panel.
fn press_panel(menu: &mut Menu, part: Rect) -> Option<MenuAction> {
    let fit = menu.fit();
    menu.click((part.x + part.w / 2.0) * fit, (part.y + part.h / 2.0) * fit)
}

fn page_of_keeper(locked: bool) -> Menu {
    let mut menu = with_access(locked);
    let more = menu.options_rect(0);
    press_panel(&mut menu, more);
    assert_eq!(menu.page(), Some(0));
    run(&mut menu, 1.0);
    menu
}

#[test]
fn a_permission_is_taken_back_at_once_and_a_sensitive_one_given_by_answering() {
    let mut menu = page_of_keeper(false);
    let (interface, keep) = (menu.permission_rect(0, 1), menu.permission_rect(0, 2));
    // A needed one has no switch.
    let needed = menu.permission_rect(0, 0);
    assert_eq!(press_panel(&mut menu, needed), None);
    let set = |held| {
        Some(MenuAction::SetPermission {
            plugin: "keeper".into(),
            permission: "interface".into(),
            held,
        })
    };
    assert_eq!(press_panel(&mut menu, interface), set(true));
    assert_eq!(press_panel(&mut menu, interface), set(false));

    assert_eq!(press_panel(&mut menu, keep), None);
    assert!(menu.consent().reviewing() && menu.consent().sensitive());
    assert!(menu.consent().wait_left() > 4.9);
    // Another file changing does not take the question away.
    menu.ask(Vec::new());
    assert!(menu.consent().reviewing());
    run(&mut menu, 1.0);
    let cancel = menu.consent().sheet((WIDTH, HEIGHT)).unwrap().refuse;
    assert_eq!(press(&mut menu, cancel), None);
    assert!(menu.consent().asking().is_none() && menu.is_open());
}

#[test]
fn the_button_under_the_permissions_takes_all_back_or_asks() {
    let mut menu = page_of_keeper(false);
    let button = menu.access_button_rect(0);
    assert_eq!(
        press_panel(&mut menu, button),
        Some(MenuAction::Revoke {
            plugin: "keeper".into()
        })
    );
    // Now it holds nothing, and the same button asks.
    assert!(menu.holders().is_empty());
    assert_eq!(press_panel(&mut menu, button), None);
    assert_eq!(menu.consent().asking().unwrap().plugin, "keeper");
}

#[test]
fn a_locked_row_asks_instead_of_switching() {
    let mut menu = with_access(true);
    let panel = menu.panel_rect();
    let row = Rect::new(panel.x + 30.0, panel.y + 90.0, 40.0, 30.0);
    assert_eq!(press_panel(&mut menu, row), None);
    run(&mut menu, 6.0);
    assert!(menu.consent().reviewing());
    let tick = menu.consent().sheet((WIDTH, HEIGHT)).unwrap().tick.unwrap();
    press(&mut menu, tick);
    assert_eq!(allow(&mut menu), allowed("keeper", &["messages.read"]));
}

#[test]
fn what_one_permission_needs_goes_on_and_off_with_it() {
    let mut keep = asked("messages.keep", true, true);
    keep.needs = Some("messages.read".into());
    let read = asked("messages.read", true, true);
    let mut menu = asking(vec![request("p", vec![read, keep])]);
    run(&mut menu, 1.0);
    let sheet = menu.consent().sheet((WIDTH, HEIGHT)).unwrap();
    let (read, keep) = (sheet.blocks[0].1.unwrap(), sheet.blocks[1].1.unwrap());
    // Keeping switches reading on with it, and reading off takes it along.
    press(&mut menu, keep);
    press(&mut menu, read);
    assert!(!menu.consent().sensitive());
    press(&mut menu, keep);
    run(&mut menu, 6.0);
    let tick = menu.consent().sheet((WIDTH, HEIGHT)).unwrap().tick.unwrap();
    press(&mut menu, tick);
    assert_eq!(
        allow(&mut menu),
        allowed("p", &["messages.read", "messages.keep"])
    );
}

#[test]
fn another_sensitive_switch_starts_the_wait_again() {
    let request = request(
        "p",
        vec![
            asked("outgoing", false, true),
            asked("messages.read", true, true),
        ],
    );
    let mut menu = asking(vec![request]);
    run(&mut menu, 6.0);
    let sheet = menu.consent().sheet((WIDTH, HEIGHT)).unwrap();
    press(&mut menu, sheet.tick.unwrap());
    assert!(menu.consent().can_allow());
    press(&mut menu, sheet.blocks[1].1.unwrap());
    assert!(!menu.consent().can_allow() && menu.consent().wait_left() > 4.9);
}

#[test]
fn one_that_asks_for_nothing_can_still_be_asked_about() {
    let mut row = plugin("bare", "Asks nothing", false);
    row.locked = true;
    row.access = Some(request("bare", Vec::new()));
    let mut menu = menu_of(vec![row]);
    open(&mut menu);
    let more = menu.options_rect(0);
    press_panel(&mut menu, more);
    run(&mut menu, 1.0);
    let button = menu.access_button_rect(0);
    assert_eq!(press_panel(&mut menu, button), None);
    run(&mut menu, 1.0);
    assert_eq!(allow(&mut menu), allowed("bare", &[]));
}

#[test]
fn every_permission_is_listed_with_who_holds_it() {
    let mut menu = with_access(false);
    let holders = menu.holders();
    assert_eq!(holders.len(), 1);
    assert_eq!(holders[0].name, "messages.read");
    assert_eq!(holders[0].plugins, ["keeper"]);

    let button = menu.holders_button_rect();
    press_panel(&mut menu, button);
    assert!(menu.showing_holders());
    let mut text = painter();
    assert!(!paint(&menu, &mut text).is_empty());
    menu.escape();
    assert!(!menu.showing_holders() && menu.is_open());
}

/// The frame of `menu` as `dev/tools/preview.py` reads it.
fn dump(menu: &Menu) {
    let mut text = painter();
    let quads = paint(menu, &mut text);
    let mut bytes = (quads.len() as u32).to_le_bytes().to_vec();
    for quad in quads {
        bytes.extend(quad.to_primitive(Rect::new(0.0, 0.0, WIDTH, HEIGHT)).0);
    }
    std::fs::write(std::env::var("DEXCORD_MENU_DUMP").unwrap(), bytes).unwrap();
}

/// Write one frame of the question, a plugin's page, the page about it or the
/// list of holders, as `DEXCORD_MENU_VIEW` says (`page`, `about`, `holders`,
/// or else the question).
#[test]
#[ignore = "manual preview helper"]
fn dump_consent_frame() {
    let view = std::env::var("DEXCORD_MENU_VIEW").unwrap_or_default();
    let mut reads = asked("messages.read", false, true);
    reads.tells =
        "It can read all your messages, direct ones too, and keep deleted ones on screen.".into();
    reads.reason = "To keep deleted messages on screen".into();
    let mut looks = asked("appearance", false, false);
    looks.tells = "It can change how Discord looks.".into();
    looks.reason = "To mark the kept messages in red".into();
    let mut stores = asked("storage", true, false);
    stores.tells = "It can keep data on this computer.".into();
    stores.reason = "To remember what you chose".into();
    let mut request = request("dexcord-keep-deleted", vec![reads, looks, stores]);
    request.warnings = vec!["It could keep copies of your messages on this computer.".into()];

    let mut menu = if view.is_empty() {
        asking(vec![request])
    } else {
        let mut row = plugin("dexcord-keep-deleted", "Keeps deleted messages", true);
        row.access = Some(request);
        row.details = dexnative::ui::about_page::Details::new(
            "dexcord-keep-deleted",
            &[
                (
                    "Installed",
                    "2026-12-31 from C:\\Users\\me\\Documents\\plugins\\dexcord-keep-deleted".into(),
                ),
                ("Changed", "no".into()),
                ("Runs", "the script main.js".into()),
            ],
            &[
                ("Version", "0.2.0".into()),
                ("Description", "Deleted messages stay on screen, marked in red".into()),
                ("Authors", "Dexcord Team".into()),
                ("License", "GPL-3.0-only".into()),
                ("Repository", "https://github.com/emrels/Dexcord".into()),
                ("Tags", "chat, moderation".into()),
                ("About", "Silinen mesajlar ekranda kalır. Her biri kırmızı zeminle işaretlenir; en fazla 256 tanesi tutulur.".into()),
            ],
            &painter(),
        );
        let mut menu = menu_of(vec![row, plugin("plain", "Asks nothing", true)]);
        open(&mut menu);
        let part = match view.as_str() {
            "page" | "about" => menu.options_rect(0),
            _ => menu.holders_button_rect(),
        };
        press_panel(&mut menu, part);
        if view == "about" {
            run(&mut menu, 0.5);
            let part = menu.options_rect(0);
            press_panel(&mut menu, part);
            run(&mut menu, 0.5);
            let part = menu.about_button_rect();
            press_panel(&mut menu, part);
        }
        menu
    };
    run(&mut menu, 2.0);
    dump(&menu);
}

#[test]
fn what_an_update_added_is_said_to_be_new_in_the_question() {
    let old = asked("outgoing", false, true);
    let new = Asked {
        added: true,
        ..old.clone()
    };
    assert_eq!(old.line(), "It can outgoing.");
    assert_eq!(new.line(), "Not allowed before: It can outgoing.");
}
