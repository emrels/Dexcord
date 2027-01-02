//! Who the server has named, what plugins make of their names and pictures,
//! and which names the client was given in place of the real ones: see
//! [`name_view`].
//!
//! [`name_view`]: super::name_view

use crate::intercept::RestRequest;
use crate::plugin_view;
use dexplugin::record::sha256_hex;
use dexplugin::runtime::{each_name, Named};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// Most people, and most answers, that are remembered. Past it names are shown
/// as they are.
const MAX_PEOPLE: usize = 200_000;
/// Most names shown otherwise that are remembered, for when one is sent back.
const MAX_SHOWN: usize = 50_000;
/// Most the pictures of plugins may hold together.
const MAX_PICTURE_BYTES: usize = 64 * 1024 * 1024;
/// How the id of a plugin's picture begins: a request for one is answered here
/// and never sent to Discord, which has no such picture.
pub(super) const PICTURE_MARK: &str = "dec0dec0";

/// One name: an account's, or a member's in one server.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Spot {
    User(String),
    Member(String, String),
}

/// Discord's ids of the pictures of an account, or of a member's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Pictures {
    pub(super) avatar: Option<String>,
    pub(super) banner: Option<String>,
}

/// An account as the server names it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Person {
    pub(super) username: String,
    pub(super) name: Option<String>,
    pub(super) bot: bool,
    pub(super) pictures: Pictures,
}

/// What a plugin is asked about: the account, and the nickname where `spot` is
/// a member, with the pictures shown there.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Was {
    pub(super) person: Person,
    pub(super) nick: Option<String>,
    pub(super) pictures: Pictures,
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

    /// What is shown there where no plugin says otherwise.
    pub(super) fn look(&self, spot: &Spot) -> Look {
        Look {
            name: self.name(spot).map(str::to_string),
            pictures: self.pictures.clone(),
        }
    }
}

/// What is shown of one name: `None` for no nickname, or no picture.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Look {
    pub(super) name: Option<String>,
    pub(super) pictures: Pictures,
}

/// Each name with what it was and what is to be shown for it.
pub(super) type Answers = HashMap<Spot, (Was, Look)>;

#[derive(Default)]
struct State {
    people: HashMap<String, Person>,
    /// What the running plugins made of a name, and of which one.
    answers: Answers,
    /// Which plugins the answers are of: it moves when they change.
    generation: u64,
    /// What the client was given in place of what, until it is given the real
    /// one again: it may still show it, and send it back.
    shown: HashMap<Spot, (Option<String>, Option<String>)>,
    me: Option<String>,
    /// What plugins show in place of pictures, by the id given to each.
    pictures: HashMap<String, Arc<Vec<u8>>>,
    picture_bytes: usize,
}

#[derive(Default)]
pub(super) struct Names {
    state: Mutex<State>,
}

/// The names found in one value, each once.
#[derive(Default)]
struct Found {
    users: Vec<String>,
    members: Vec<(String, String, Option<String>, Pictures)>,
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

/// What `entry` says of `key`, and `before` where it says nothing of it.
fn said(entry: &Map<String, Value>, key: &str, before: Option<String>) -> Option<String> {
    if entry.contains_key(key) {
        text(entry, key)
    } else {
        before
    }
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

    /// Keep a plugin's picture, and return the id the client asks for it by.
    /// `None` where there is no room for one more.
    pub(super) fn hold(&self, content: Vec<u8>) -> Option<String> {
        let id = format!("{PICTURE_MARK}{}", &sha256_hex(&content)[..24]);
        let mut state = self.lock();
        if !state.pictures.contains_key(&id) {
            if state.picture_bytes + content.len() > MAX_PICTURE_BYTES {
                return None;
            }
            state.picture_bytes += content.len();
            state.pictures.insert(id.clone(), Arc::new(content));
        }
        Some(id)
    }

    /// What the picture of `id` holds, if a plugin gave it.
    pub(super) fn picture(&self, id: &str) -> Option<Arc<Vec<u8>>> {
        self.lock().pictures.get(id).cloned()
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
                let before = (self.people.get(&id))
                    .map(|person| person.pictures.clone())
                    .unwrap_or_default();
                let person = Person {
                    pictures: Pictures {
                        avatar: said(entry, "avatar", before.avatar),
                        banner: said(entry, "banner", before.banner),
                    },
                    username,
                    name: text(entry, "global_name"),
                    bot: entry.get("bot") == Some(&Value::Bool(true)),
                };
                self.people.insert(id.clone(), person);
                found.users.push(id);
            }
            Named::Member { entry, guild, user } => {
                let nick = text(entry, "nick");
                let pictures = Pictures {
                    avatar: text(entry, "avatar"),
                    banner: text(entry, "banner"),
                };
                (found.members).push((guild.to_string(), user.to_string(), nick, pictures));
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
        let members = (found.members.iter()).map(|(guild, user, nick, pictures)| {
            let spot = Spot::Member(guild.clone(), user.clone());
            (spot, user, Some((nick.clone(), pictures.clone())))
        });
        users
            .chain(members)
            .filter_map(|(spot, user, member)| {
                // A member of whom only the id was ever told is not asked about.
                let person = self.people.get(user)?.clone();
                let (nick, pictures) = member.unwrap_or_else(|| (None, person.pictures.clone()));
                let was = Was {
                    person,
                    nick,
                    pictures,
                };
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
            let member = matches!(spot, Spot::Member(..));
            let real = text(entry, field);
            let answer = answers.get(&spot).or_else(|| self.answers.get(&spot));
            if let Some((was, now)) = answer {
                let (was, now) = (&was.pictures, &now.pictures);
                for (key, was, now) in [
                    ("avatar", &was.avatar, &now.avatar),
                    ("banner", &was.banner, &now.banner),
                ] {
                    // A user of whom the field is left out is only a part of
                    // one; a member may leave out that it has none of its own.
                    let there = member || entry.contains_key(key);
                    if there && now != was && text(entry, key) == *was {
                        entry.insert(key.to_string(), json!(now));
                        changed = true;
                    }
                }
            }
            let instead = answer.and_then(|(was, now)| {
                let of_this = match spot {
                    Spot::User(_) => was.person.name == real,
                    Spot::Member(..) => was.nick == real,
                };
                let other = now.name.as_deref() != was.name(&spot);
                (of_this && other).then(|| now.name.clone())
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
