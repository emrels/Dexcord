//! Who the server has named, what plugins make of those names, and which the
//! client was given in place of the real ones: see [`name_view`].
//!
//! [`name_view`]: super::name_view

use crate::intercept::RestRequest;
use crate::plugin_view;
use dexplugin::runtime::{each_name, Named};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

/// Most people, and most answers, that are remembered. Past it names are shown
/// as they are.
const MAX_PEOPLE: usize = 200_000;
/// Most names shown otherwise that are remembered, for when one is sent back.
const MAX_SHOWN: usize = 50_000;

/// One name: an account's, or a member's in one server.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Spot {
    User(String),
    Member(String, String),
}

/// An account as the server names it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Person {
    pub(super) username: String,
    pub(super) name: Option<String>,
    pub(super) bot: bool,
}

/// What a plugin is asked about: the account, and the nickname where `spot` is
/// a member.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Was {
    pub(super) person: Person,
    pub(super) nick: Option<String>,
}

impl Was {
    /// The name at `spot` as it is; `None` for no nickname.
    pub(super) fn name(&self, spot: &Spot) -> Option<&str> {
        match spot {
            Spot::User(_) => {
                let name = self.person.name.as_deref();
                Some(name.unwrap_or(&self.person.username))
            }
            Spot::Member(..) => self.nick.as_deref(),
        }
    }
}

/// What is shown in place of a name; `None` for no nickname.
pub(super) type Instead = Option<String>;

/// Each name with what it was and what is to be shown for it.
pub(super) type Answers = HashMap<Spot, (Was, Instead)>;

#[derive(Default)]
struct State {
    people: HashMap<String, Person>,
    /// What the running plugins made of a name, and of which one.
    answers: Answers,
    /// Which plugins the answers are of: it moves when they change.
    generation: u64,
    /// What the client was given in place of what, until it is given the real
    /// one again: it may still show it, and send it back.
    shown: HashMap<Spot, (Instead, Option<String>)>,
    me: Option<String>,
}

#[derive(Default)]
pub(super) struct Names {
    state: Mutex<State>,
}

/// The names found in one value, each once.
#[derive(Default)]
struct Found {
    users: Vec<String>,
    members: Vec<(String, String, Option<String>)>,
}

/// What of one value is still to be asked about.
pub(super) struct Unanswered {
    pub(super) names: Vec<(Spot, Was)>,
    /// To be given to [`Names::give`] with the answers.
    pub(super) generation: u64,
}

/// Whether `text` can hold a name: nothing else does, and most of what the
/// server says holds none.
pub(super) fn holds_names(text: &str) -> bool {
    text.contains("\"username\"") || text.contains("\"joined_at\"")
}

fn text(entry: &Map<String, Value>, key: &str) -> Option<String> {
    entry.get(key).and_then(Value::as_str).map(str::to_string)
}

impl Names {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ask anew from now on: other plugins run, or the same ones anew.
    pub(super) fn forget_answers(&self) {
        let mut state = self.lock();
        state.answers.clear();
        state.generation += 1;
    }

    /// Whether the client may still show a name that is not the real one.
    pub(super) fn showing(&self) -> bool {
        !self.lock().shown.is_empty()
    }

    /// The account the client is signed in as.
    pub(super) fn signed_in_as(&self, me: Option<String>) {
        self.lock().me = me;
    }

    /// Note who `value`, of the server `guild`, names, and what of it there is
    /// no answer for. `None` where it names nobody.
    pub(super) fn unanswered(&self, value: &mut Value, guild: Option<&str>) -> Option<Unanswered> {
        let mut state = self.lock();
        let found = state.find(value, guild);
        if found.users.is_empty() && found.members.is_empty() {
            return None;
        }
        Some(Unanswered {
            names: state.unanswered(&found),
            generation: state.generation,
        })
    }

    /// Put `answers`, and what was answered before, into `value`, and keep
    /// them where `complete` and the plugins are still those of `generation`.
    /// True if `value` changed.
    pub(super) fn give(
        &self,
        value: &mut Value,
        guild: Option<&str>,
        answers: Answers,
        complete: bool,
        generation: u64,
    ) -> bool {
        let mut state = self.lock();
        let changed = state.apply(value, guild, &answers);
        // An answer that a plugin had no part in is asked for again.
        if complete
            && state.generation == generation
            && state.answers.len() + answers.len() <= MAX_PEOPLE
        {
            state.answers.extend(answers);
        }
        changed
    }

    /// Put back, in what the client saves, each name it was shown in place of
    /// the real one. True if `req` changed.
    pub(super) fn restore(&self, req: &mut RestRequest) -> bool {
        if !req.method.eq_ignore_ascii_case("PATCH") || !plugin_view::is_api(req) {
            return false;
        }
        let state = self.lock();
        let own = |who: &str| match who {
            "@me" | "%40me" => state.me.clone(),
            who => Some(who.to_string()),
        };
        let path = req.uri.split('?').next().unwrap_or_default();
        let segments: Vec<&str> = path.split('/').collect();
        let (spot, field) = match segments[..] {
            ["", "api", _, "users", "@me" | "%40me"] => (own("@me").map(Spot::User), "global_name"),
            ["", "api", _, "guilds", guild, "members", who] => (
                own(who).map(|user| Spot::Member(guild.to_string(), user)),
                "nick",
            ),
            _ => return false,
        };
        let Some((shown, real)) = spot.and_then(|spot| state.shown.get(&spot)) else {
            return false;
        };
        let Ok(mut body) = serde_json::from_slice::<Value>(&req.body) else {
            return false;
        };
        let Some(sent) = body.get_mut(field) else {
            return false;
        };
        // No nickname is sent as an empty one or as `null`.
        if sent.as_str().unwrap_or_default().trim() != shown.as_deref().unwrap_or_default() {
            return false;
        }
        *sent = json!(real);
        req.body = body.to_string().into_bytes();
        true
    }
}

impl State {
    /// Note who `value` names, and return the names it holds.
    fn find(&mut self, value: &mut Value, guild: Option<&str>) -> Found {
        let mut found = Found::default();
        each_name(value, guild, &mut |named| match named {
            Named::User(entry) => {
                // A part of a user, without the display name, does not say
                // what that is.
                let (Some(id), Some(username), true) = (
                    text(entry, "id"),
                    text(entry, "username"),
                    entry.contains_key("global_name"),
                ) else {
                    return;
                };
                if self.people.len() >= MAX_PEOPLE && !self.people.contains_key(&id) {
                    return;
                }
                let person = Person {
                    username,
                    name: text(entry, "global_name"),
                    bot: entry.get("bot") == Some(&Value::Bool(true)),
                };
                self.people.insert(id.clone(), person);
                found.users.push(id);
            }
            Named::Member { entry, guild, user } => {
                let nick = text(entry, "nick");
                (found.members).push((guild.to_string(), user.to_string(), nick));
            }
        });
        found.users.sort_unstable();
        found.users.dedup();
        found.members.sort_unstable();
        found.members.dedup();
        found
    }

    /// What `found` has that no answer is held for.
    fn unanswered(&self, found: &Found) -> Vec<(Spot, Was)> {
        let users = (found.users.iter()).map(|user| (Spot::User(user.clone()), user, None));
        let members = (found.members.iter()).map(|(guild, user, nick)| {
            (
                Spot::Member(guild.clone(), user.clone()),
                user,
                nick.clone(),
            )
        });
        users
            .chain(members)
            .filter_map(|(spot, user, nick)| {
                // A member of whom only the id was ever told is not asked about.
                let person = self.people.get(user)?.clone();
                let was = Was { person, nick };
                let answered = self.answers.get(&spot).is_some_and(|(of, _)| *of == was);
                (!answered).then_some((spot, was))
            })
            .collect()
    }

    /// Put the answers into `value`, noting what is shown in place of what.
    /// True if it changed.
    fn apply(&mut self, value: &mut Value, guild: Option<&str>, answers: &Answers) -> bool {
        let mut changed = false;
        each_name(value, guild, &mut |named| {
            let (spot, entry, field) = match named {
                Named::User(entry) => {
                    let Some(id) = text(entry, "id") else { return };
                    if !entry.contains_key("global_name") {
                        return;
                    }
                    (Spot::User(id), entry, "global_name")
                }
                Named::Member { entry, guild, user } => (
                    Spot::Member(guild.to_string(), user.to_string()),
                    entry,
                    "nick",
                ),
            };
            let real = text(entry, field);
            let answer = answers.get(&spot).or_else(|| self.answers.get(&spot));
            let instead = answer.and_then(|(was, now)| {
                let of_this = match spot {
                    Spot::User(_) => was.person.name == real,
                    Spot::Member(..) => was.nick == real,
                };
                (of_this && now.as_deref() != was.name(&spot)).then(|| now.clone())
            });
            let Some(now) = instead else {
                // Given as it is: what is saved of it from now on is meant.
                self.shown.remove(&spot);
                return;
            };
            // One that cannot be noted is not changed: it could not be put back.
            if self.shown.len() >= MAX_SHOWN && !self.shown.contains_key(&spot) {
                return;
            }
            self.shown.insert(spot, (now.clone(), real));
            entry.insert(field.to_string(), json!(now));
            changed = true;
        });
        changed
    }
}
