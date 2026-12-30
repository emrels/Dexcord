//! The question about a plugin's permissions: what it takes to say yes.

use crate::dexnative_menu::{menu, paint, painter, run, HEIGHT, WIDTH};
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
fn a_no_needs_no_wait() {
    let mut menu = asking(vec![request("p", vec![asked("outgoing", false, true)])]);
    let refuse = menu.consent().sheet((WIDTH, HEIGHT)).unwrap().refuse;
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

/// Write one frame of the question for `dev/tools/preview.py`.
#[test]
#[ignore = "manual preview helper"]
fn dump_consent_frame() {
    let mut reads = asked("messages.read", false, true);
    reads.tells = "It can read all your messages, direct ones too.".into();
    reads.reason = "To keep deleted messages on screen".into();
    let mut looks = asked("appearance", false, false);
    looks.tells = "It can change how Discord looks.".into();
    looks.reason = "To mark the kept messages in red".into();
    let mut stores = asked("storage", true, false);
    stores.tells = "It can keep data on this computer.".into();
    stores.reason = "To remember what you chose".into();
    let mut request = request("dexcord-keep-deleted", vec![reads, looks, stores]);
    request.warnings = vec!["It could keep copies of your messages on this computer.".into()];

    let mut menu = asking(vec![request]);
    run(&mut menu, 2.0);
    let mut text = painter();
    let quads = paint(&menu, &mut text);
    let mut bytes = (quads.len() as u32).to_le_bytes().to_vec();
    for quad in quads {
        bytes.extend(quad.to_primitive(Rect::new(0.0, 0.0, WIDTH, HEIGHT)).0);
    }
    std::fs::write(std::env::var("DEXCORD_MENU_DUMP").unwrap(), bytes).unwrap();
}
