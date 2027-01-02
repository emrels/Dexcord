//! The names the client is shown people by, as plugins have them. Only what is
//! given to this client changes: what Discord says is what plugins are told
//! and what the client sends back.

use super::PluginProxyInterceptor;
use crate::intercept::RestRequest;
use crate::plugin_view;
use dexplugin::runtime::{each_name, usable_name, Named};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use tracing::error;

/// Most people, and most answers, that are remembered. Past it names are shown
/// as they are.
const MAX_PEOPLE: usize = 200_000;
/// Most names shown otherwise that are remembered, for when one is sent back.
const MAX_SHOWN: usize = 50_000;
/// Most names a plugin is asked about in one call.
const ASKED_AT_ONCE: usize = 200;

/// One name: an account's, or a member's in one server.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Spot {
    User(String),
    Member(String, String),
}

/// An account as the server names it.
#[derive(Debug, Clone, PartialEq)]
struct Person {
    username: String,
    name: Option<String>,
    bot: bool,
}

/// What a plugin is asked about: the account, and the nickname where `spot` is
/// a member.
#[derive(Debug, Clone, PartialEq)]
struct Was {
    person: Person,
    nick: Option<String>,
}

impl Was {
    /// The name at `spot` as it is; `None` for no nickname.
    fn name(&self, spot: &Spot) -> Option<&str> {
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
type Instead = Option<String>;

#[derive(Default)]
struct State {
    people: HashMap<String, Person>,
    /// What the running plugins made of a name, and of which one.
    answers: HashMap<Spot, (Was, Instead)>,
    /// What the client was given in place of what, kept after the plugins go:
    /// it may still show it, and send it back.
    shown: HashMap<Spot, (Instead, Option<String>)>,
    me: Option<String>,
}

#[derive(Default)]
pub(super) struct Names {
    state: Mutex<State>,
}

impl Names {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ask anew from now on: other plugins run, or the same ones anew.
    pub(super) fn forget_answers(&self) {
        self.lock().answers.clear();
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
        if sent.as_str().unwrap_or_default() != shown.as_deref().unwrap_or_default() {
            return false;
        }
        *sent = json!(real);
        req.body = body.to_string().into_bytes();
        true
    }
}

/// The names found in one value, each once.
#[derive(Default)]
struct Found {
    users: Vec<String>,
    members: Vec<(String, String, Option<String>)>,
}

fn text(entry: &Map<String, Value>, key: &str) -> Option<String> {
    entry.get(key).and_then(Value::as_str).map(str::to_string)
}

/// Note who `value` names, and return the names it holds.
fn find(state: &mut State, value: &mut Value, guild: Option<&str>) -> Found {
    let mut found = Found::default();
    each_name(value, guild, &mut |named| match named {
        Named::User(entry) => {
            let (Some(id), Some(username)) = (text(entry, "id"), text(entry, "username")) else {
                return;
            };
            if state.people.len() >= MAX_PEOPLE && !state.people.contains_key(&id) {
                return;
            }
            let person = Person {
                username,
                name: text(entry, "global_name"),
                bot: entry.get("bot") == Some(&Value::Bool(true)),
            };
            state.people.insert(id.clone(), person);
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

impl State {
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

    /// The name to show at `spot` in place of `real`, noted as shown.
    fn instead(&mut self, spot: Spot, real: Option<String>, now: &Instead) -> bool {
        // One that cannot be noted is not changed: it could not be put back.
        if self.shown.len() >= MAX_SHOWN && !self.shown.contains_key(&spot) {
            return false;
        }
        self.shown.insert(spot, (now.clone(), real));
        true
    }

    /// Put the answers into `value`. True if it changed.
    fn apply(
        &mut self,
        value: &mut Value,
        guild: Option<&str>,
        answers: &HashMap<Spot, (Was, Instead)>,
    ) -> bool {
        let mut changed = false;
        each_name(value, guild, &mut |named| {
            let (spot, entry, field) = match named {
                Named::User(entry) => {
                    let Some(id) = text(entry, "id") else { return };
                    (Spot::User(id), entry, "global_name")
                }
                Named::Member { entry, guild, user } => (
                    Spot::Member(guild.to_string(), user.to_string()),
                    entry,
                    "nick",
                ),
            };
            let Some((was, now)) = answers.get(&spot).or_else(|| self.answers.get(&spot)) else {
                return;
            };
            let real = text(entry, field);
            let of_this = match spot {
                Spot::User(_) => was.person.name == real,
                Spot::Member(..) => was.nick == real,
            };
            if !of_this || now.as_deref() == was.name(&spot) {
                return;
            }
            let now = now.clone();
            if self.instead(spot, real, &now) {
                entry.insert(field.to_string(), json!(now));
                changed = true;
            }
        });
        changed
    }
}

/// What a plugin is shown of one name, with what is made of it so far.
fn asked(spot: &Spot, was: &Was, now: &Instead) -> Value {
    let person = &was.person;
    let name = person.name.as_deref().unwrap_or(&person.username);
    match spot {
        Spot::User(id) => json!({
            "id": id,
            "username": person.username,
            "name": now.as_deref().unwrap_or(name),
            "bot": person.bot,
        }),
        Spot::Member(guild, user) => json!({
            "userId": user,
            "guildId": guild,
            "username": person.username,
            "name": name,
            "nick": now,
            "bot": person.bot,
        }),
    }
}

impl PluginProxyInterceptor {
    /// Whether a plugin has a say in the names shown.
    async fn views_names(&self) -> bool {
        (self.plugins.read().await.iter()).any(|slot| slot.views_names)
    }

    /// `value`, which belongs to the server `guild` where nothing in it says
    /// otherwise, with names as plugins have them. True if it changed.
    async fn view_names(&self, value: &mut Value, guild: Option<&str>) -> bool {
        let (found, unanswered) = {
            let mut state = self.names.lock();
            let found = find(&mut state, value, guild);
            let unanswered = state.unanswered(&found);
            (found, unanswered)
        };
        if found.users.is_empty() && found.members.is_empty() {
            return false;
        }
        let (answers, complete) = self.ask_names(unanswered).await;
        let mut state = self.names.lock();
        let changed = state.apply(value, guild, &answers);
        // An answer that a plugin had no part in is asked for again.
        if complete && state.answers.len() + answers.len() <= MAX_PEOPLE {
            state.answers.extend(answers);
        }
        changed
    }

    /// Ask each plugin about `names`, each seeing what the ones before it made
    /// of them. False if one could not be asked.
    async fn ask_names(&self, names: Vec<(Spot, Was)>) -> (HashMap<Spot, (Was, Instead)>, bool) {
        let mut complete = true;
        let mut names: Vec<(Spot, Was, Instead)> = (names.into_iter())
            .map(|(spot, was)| {
                let now = was.name(&spot).map(str::to_string);
                (spot, was, now)
            })
            .collect();
        for plugin in self.instances(|slot| slot.views_names).await {
            let mut plugin = plugin.lock().await;
            for event in ["userView", "memberView"] {
                let of_event = |spot: &Spot| matches!(spot, Spot::User(_)) == (event == "userView");
                let theirs: Vec<usize> = (0..names.len())
                    .filter(|&at| of_event(&names[at].0))
                    .collect();
                for part in theirs.chunks(ASKED_AT_ONCE) {
                    if !plugin.takes_name_view(event) {
                        // It listens, but waits for its share of time.
                        complete &= !plugin.listens_for(event);
                        break;
                    }
                    let shown: Vec<Value> = (part.iter())
                        .map(|&at| asked(&names[at].0, &names[at].1, &names[at].2))
                        .collect();
                    let answered = match plugin.on_name_view(event, &shown).await {
                        Ok(answered) => answered,
                        Err(e) => {
                            error!(
                                plugin = %plugin.manifest_name(),
                                "Plugin failed on names being shown: {e}"
                            );
                            complete = false;
                            break;
                        }
                    };
                    for (&at, change) in part.iter().zip(answered) {
                        let Some(change) = change else { continue };
                        let (spot, _, now) = &mut names[at];
                        match spot {
                            Spot::User(_) => {
                                if let Some(name) = change.name.filter(|name| usable_name(name)) {
                                    *now = Some(name);
                                }
                            }
                            Spot::Member(..) => match change.nick {
                                Some(nick) if nick.is_empty() => *now = None,
                                Some(nick) if usable_name(&nick) => *now = Some(nick),
                                _ => {}
                            },
                        }
                    }
                }
            }
        }
        let answers = (names.into_iter())
            .map(|(spot, was, now)| (spot, (was, now)))
            .collect();
        (answers, complete)
    }

    /// A message of the server with names as plugins have them; `None` where
    /// it stays as it is.
    pub(super) async fn view_frame_names(&self, text: &str) -> Option<String> {
        // Nothing else holds a name; most frames hold none.
        if !(text.contains("\"username\"") || text.contains("\"joined_at\""))
            || !self.views_names().await
        {
            return None;
        }
        let mut frame: Value = serde_json::from_str(text).ok()?;
        let kind = frame["t"].as_str()?.to_string();
        let data = frame.get_mut("d")?;
        if kind == "READY" {
            let me = data["user"]["id"].as_str().map(str::to_string);
            self.names.lock().me = me;
        }
        // These name their server by `id` only.
        let guild = matches!(
            kind.as_str(),
            "INITIAL_GUILD" | "GUILD_CREATE" | "GUILD_UPDATE"
        )
        .then(|| data["id"].as_str().map(str::to_string))
        .flatten();
        self.view_names(data, guild.as_deref())
            .await
            .then(|| frame.to_string())
    }

    /// An answer to the client's request with names as plugins have them;
    /// `None` where it stays as it is.
    pub(super) async fn view_answer_names(
        &self,
        req: &RestRequest,
        body: &[u8],
    ) -> Option<Vec<u8>> {
        if plugin_view::is_private(req) || !self.views_names().await {
            return None;
        }
        let mut answer: Value = serde_json::from_slice(body).ok()?;
        let (path, query) = req.uri.split_once('?').unwrap_or((&req.uri, ""));
        let segments: Vec<&str> = path.split('/').collect();
        let guild = match segments[..] {
            ["", "api", _, "guilds", guild, ..] => Some(guild),
            _ => (query.split('&')).find_map(|pair| pair.strip_prefix("guild_id=")),
        };
        self.view_names(&mut answer, guild)
            .await
            .then(|| answer.to_string().into_bytes())
    }
}
