//! The names in what Discord sends: where they are, what a script is shown of
//! them, and how its answers are put in.
//!
//! The same frames carry tokens, an e-mail address and a phone number. Only the
//! fields named here are read, and only they reach a script.

use serde::Deserialize;
use serde_json::{Map, Value};

/// Longest name a script may have shown, in bytes; Discord's own limit is lower.
const MAX_NAME: usize = 128;
/// Longest answer that is read, for all the names of one call.
const MAX_ANSWER: usize = 1024 * 1024;

/// One name found in what Discord sends: the object that holds it.
pub enum Named<'a> {
    /// A user, whose `global_name` is the name shown where there is no
    /// nickname.
    User(&'a mut Map<String, Value>),
    /// A member of a server, whose `nick` is the nickname there.
    Member {
        entry: &'a mut Map<String, Value>,
        guild: &'a str,
        user: &'a str,
    },
}

/// Call `found` for each user and member in `value`, which belongs to the
/// server `guild` where nothing in it says otherwise.
pub fn each_name(value: &mut Value, guild: Option<&str>, found: &mut dyn FnMut(Named)) {
    visit(value, guild, None, found);
}

/// `of` is the id of the user `value` is the membership of, where `value` does
/// not say so itself.
fn visit(value: &mut Value, guild: Option<&str>, of: Option<&str>, found: &mut dyn FnMut(Named)) {
    let entry = match value {
        Value::Array(items) => {
            for item in items {
                visit(item, guild, of, found);
            }
            return;
        }
        Value::Object(entry) => entry,
        _ => return,
    };
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_string);
    // A server names itself by `id`, what belongs to one by `guild_id`.
    let guild = text(entry.get("guild_id"))
        .or_else(|| {
            let server = entry.get("members").is_some_and(Value::is_array);
            text(entry.get("id")).filter(|_| server)
        })
        .or_else(|| guild.map(str::to_string));
    let id = text(entry.get("id"));

    if id.is_some() && entry.get("username").is_some_and(Value::is_string) {
        found(Named::User(entry));
    }
    if is_member(entry) {
        let user = text(entry.get("user").and_then(|user| user.get("id")))
            .or_else(|| text(entry.get("user_id")))
            .or_else(|| of.map(str::to_string));
        if let (Some(guild), Some(user)) = (&guild, &user) {
            found(Named::Member { entry, guild, user });
        }
    }

    // A message says who wrote it beside that author's membership, a mention
    // holds the membership of the user it is.
    let member_of = text(entry.get("author").and_then(|author| author.get("id"))).or(id);
    // A webhook's name is whatever its message says it is.
    let webhook = entry.get("webhook_id").is_some_and(|id| !id.is_null());
    // At sign-in, members come in one list for each server, in their order.
    let servers: Vec<Option<String>> = match entry.get("guilds").and_then(Value::as_array) {
        Some(guilds) if entry.contains_key("merged_members") => (guilds.iter())
            .map(|server| text(server.get("id")))
            .collect(),
        _ => Vec::new(),
    };

    for (key, child) in entry.iter_mut() {
        match key.as_str() {
            "merged_members" => {
                let lists = child.as_array_mut().into_iter().flatten();
                for (list, server) in lists.zip(&servers) {
                    visit(list, server.as_deref(), None, found);
                }
            }
            "author" if webhook => {}
            "member" => visit(child, guild.as_deref(), member_of.as_deref(), found),
            _ => visit(child, guild.as_deref(), None, found),
        }
    }
}

/// Whether `entry` says how someone belongs to a server: a server has roles
/// too, but as objects.
fn is_member(entry: &Map<String, Value>) -> bool {
    entry.contains_key("joined_at")
        && (entry.get("roles").and_then(Value::as_array))
            .is_some_and(|roles| roles.iter().all(Value::is_string))
}

/// What a script set otherwise in one name it was shown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct NameChange {
    /// `userView`: the name to show.
    #[serde(default)]
    pub name: Option<String>,
    /// `memberView`: the nickname to show; an empty one shows none.
    #[serde(default)]
    pub nick: Option<String>,
    /// The picture to show, by its path in the plugin's folder; `Some(None)`
    /// shows none.
    #[serde(default, deserialize_with = "set")]
    pub avatar: Option<Option<String>>,
    /// The same for the banner.
    #[serde(default, deserialize_with = "set")]
    pub banner: Option<Option<String>>,
}

/// A `null` that is there sets nothing shown; one left out sets nothing.
fn set<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(value).map(Some)
}

/// Whether `name` can be shown as someone's name.
pub fn usable_name(name: &str) -> bool {
    let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    !name.trim().is_empty() && name.len() <= MAX_NAME && !name.chars().any(breaks)
}

/// Read a script's answer to `userView` or `memberView`: one entry for each of
/// `count` names, `None` where it changed nothing. `None` for all if
/// unreadable.
pub(crate) fn changes(answer: &str, count: usize) -> Option<Vec<Option<NameChange>>> {
    if answer.len() > MAX_ANSWER {
        return None;
    }
    let changes: Vec<Option<NameChange>> = serde_json::from_str(answer).ok()?;
    (changes.len() == count).then_some(changes)
}
