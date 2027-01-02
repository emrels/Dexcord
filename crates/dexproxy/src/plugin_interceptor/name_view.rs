//! The names the client is shown people by, as plugins have them. Only what is
//! given to this client changes: what Discord says is what plugins are told
//! and what the client sends back.

use super::names::{holds_names, Answers, Instead, Spot, Was};
use super::PluginProxyInterceptor;
use crate::intercept::RestRequest;
use crate::plugin_view;
use dexplugin::runtime::usable_name;
use serde_json::{json, Value};
use tracing::error;

/// Most names a plugin is asked about in one call.
const ASKED_AT_ONCE: usize = 200;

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
    /// Whether names are to be looked at: a plugin has a say in them, or the
    /// client shows changed ones and may now be given them as they are.
    async fn looks_at_names(&self) -> bool {
        self.names.showing() || (self.plugins.read().await.iter()).any(|slot| slot.views_names)
    }

    /// `value`, which belongs to the server `guild` where nothing in it says
    /// otherwise, with names as plugins have them. True if it changed.
    async fn view_names(&self, value: &mut Value, guild: Option<&str>) -> bool {
        let Some(unanswered) = self.names.unanswered(value, guild) else {
            return false;
        };
        let (answers, complete) = self.ask_names(unanswered.names).await;
        (self.names).give(value, guild, answers, complete, unanswered.generation)
    }

    /// Ask each plugin about `names`, each seeing what the ones before it made
    /// of them. False if the answers are not to be kept.
    async fn ask_names(&self, names: Vec<(Spot, Was)>) -> (Answers, bool) {
        let mut names: Vec<(Spot, Was, Instead)> = (names.into_iter())
            .map(|(spot, was)| {
                let now = was.name(&spot).map(str::to_string);
                (spot, was, now)
            })
            .collect();
        let plugins = self.instances(|slot| slot.views_names).await;
        let mut complete = !plugins.is_empty();
        for plugin in plugins {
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
                        // Discord trims a name it saves: so is what is shown,
                        // to be known again when it is sent back.
                        match spot {
                            Spot::User(_) => {
                                let name = change.name.map(|name| name.trim().to_string());
                                if let Some(name) = name.filter(|name| usable_name(name)) {
                                    *now = Some(name);
                                }
                            }
                            Spot::Member(..) => match change.nick.as_deref().map(str::trim) {
                                Some("") => *now = None,
                                Some(nick) if usable_name(nick) => *now = Some(nick.into()),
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
        if !holds_names(text) || !self.looks_at_names().await {
            return None;
        }
        let mut frame: Value = serde_json::from_str(text).ok()?;
        let kind = frame["t"].as_str()?.to_string();
        let data = frame.get_mut("d")?;
        if kind == "READY" {
            let me = data["user"]["id"].as_str().map(str::to_string);
            self.names.signed_in_as(me);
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
        if plugin_view::is_private(req)
            || !std::str::from_utf8(body).is_ok_and(holds_names)
            || !self.looks_at_names().await
        {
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
