//! Which permissions a script's code appears to use, read from its text. It is
//! a hint for the author and no rule: what a script may do is decided as it
//! runs, and a script can name a member in a way this does not see.

use crate::api::EVENTS;
use crate::permission::{Permission, PERMISSIONS};

/// What calls a member that needs a permission; events are told by their names.
const CALLS: [(&str, Permission); 18] = [
    ("users.get(", Permission::Directory),
    ("users.me(", Permission::Directory),
    ("guilds.get(", Permission::Directory),
    ("channels.get(", Permission::Directory),
    ("members.get(", Permission::Directory),
    ("voice.get(", Permission::Directory),
    (".keep(", Permission::MessagesKeep),
    (".style(", Permission::Appearance),
    (".block(", Permission::Block),
    ("presence.refresh(", Permission::Presence),
    ("ui.slot(", Permission::Interface),
    ("ui.menu(", Permission::Interface),
    ("device.copy(", Permission::DeviceClipboard),
    ("device.openLink(", Permission::DeviceOpen),
    ("device.saveFile(", Permission::DeviceSave),
    ("storage.get(", Permission::Storage),
    ("storage.set(", Permission::Storage),
    ("storage.delete(", Permission::Storage),
];

/// The permissions the code in `sources` appears to use, each a single action,
/// in the order of the permission table. Comments do not count.
pub fn used_permissions<'a>(sources: impl IntoIterator<Item = &'a str>) -> Vec<Permission> {
    let code: Vec<String> = sources.into_iter().map(without_comments).collect();
    let holds = |part: &str| code.iter().any(|code| code.contains(part));
    let named = |name: &str| {
        ['"', '\'', '`']
            .iter()
            .any(|q| holds(&format!("{q}{name}{q}")))
    };
    let events = (EVENTS.iter())
        .filter(|event| named(event.name))
        .filter_map(|event| event.permission);
    let calls = (CALLS.iter()).filter(|(call, _)| holds(call));
    let used: Vec<Permission> = events.chain(calls.map(|(_, needs)| *needs)).collect();
    (PERMISSIONS.iter())
        .map(|entry| entry.permission)
        .filter(|permission| used.contains(permission))
        .collect()
}

/// `source` with each comment replaced by a space. Strings are left as they
/// are, so that `"https://…"` does not start a comment.
fn without_comments(source: &str) -> String {
    let mut code = String::with_capacity(source.len());
    let mut rest = source.chars().peekable();
    let mut quote = None;
    while let Some(c) = rest.next() {
        if c == '\\' {
            code.push(c);
            code.extend(rest.next());
            continue;
        }
        match (quote, c, rest.peek()) {
            (Some(open), _, _) => {
                // Only a template's string goes on past the end of its line.
                if c == open || c == '\n' && open != '`' {
                    quote = None;
                }
                code.push(c);
            }
            (None, '"' | '\'' | '`', _) => {
                quote = Some(c);
                code.push(c);
            }
            (None, '/', Some('/')) => {
                while rest.next_if(|c| *c != '\n').is_some() {}
                code.push(' ');
            }
            (None, '/', Some('*')) => {
                // One that never ends is none, as in the pattern `/[/*]/`.
                let mut ahead = rest.clone();
                ahead.next();
                let mut star = false;
                if ahead.by_ref().any(|c| {
                    let ends = star && c == '/';
                    star = c == '*';
                    ends
                }) {
                    rest = ahead;
                    code.push(' ');
                } else {
                    code.push(c);
                }
            }
            _ => code.push(c),
        }
    }
    code
}
