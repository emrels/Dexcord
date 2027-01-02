//! The names and pictures the client is shown people by, as plugins have them.
//! Only what is given to this client changes: what Discord says is what plugins
//! are told and what the client sends back.

use super::names::{holds_names, Answers, Look, Spot, Was, PICTURE_MARK};
use super::PluginProxyInterceptor;
use crate::intercept::{RestRequest, RestResponse};
use crate::plugin_view;
use dexplugin::manifest::LoadedPlugin;
use dexplugin::package;
use dexplugin::runtime::{usable_name, NameChange, PluginInstance};
use http::header::{HeaderValue, CONTENT_TYPE};
use http::HeaderMap;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{error, warn};

/// Most names a plugin is asked about in one call.
const ASKED_AT_ONCE: usize = 200;
/// Where a profile says a second time what the banner of the account, and of
/// the member, is.
const PROFILE_BANNERS: [(&str, &str); 2] = [
    ("user", "user_profile"),
    ("guild_member", "guild_member_profile"),
];

/// The id of a plugin's picture that `path` asks Discord's image server for:
/// as an avatar or a banner, and nowhere else, so that a file someone named
/// like one is left alone.
fn picture_asked(path: &str) -> Option<&str> {
    let segments: Vec<&str> = path.split('/').collect();
    let file = match segments[..] {
        ["", "avatars" | "banners", _, file] => file,
        ["", "guilds", _, "users", _, "avatars" | "banners", file] => file,
        _ => return None,
    };
    let id = file.split('.').next().unwrap_or_default();
    let ours =
        id.len() == 32 && id.starts_with(PICTURE_MARK) && id.bytes().all(|b| b.is_ascii_hexdigit());
    ours.then_some(id)
}

/// Take into `now` what a plugin set. False where it set a picture that it
/// does not list.
fn apply(spot: &Spot, now: &mut Look, change: NameChange, pictures: &PictureIds) -> bool {
    // Discord trims a name it saves: so is what is shown, to be known again
    // when it is sent back.
    match spot {
        Spot::User(_) => {
            let name = change.name.map(|name| name.trim().to_string());
            if let Some(name) = name.filter(|name| usable_name(name)) {
                now.name = Some(name);
            }
        }
        Spot::Member(..) => match change.nick.as_deref().map(str::trim) {
            Some("") => now.name = None,
            Some(nick) if usable_name(nick) => now.name = Some(nick.into()),
            _ => {}
        },
    }
    let mut listed = true;
    for (shown, set) in [
        (&mut now.pictures.avatar, change.avatar),
        (&mut now.pictures.banner, change.banner),
    ] {
        match set {
            Some(Some(path)) => match pictures.get(&path) {
                Some(id) => *shown = Some(id.clone()),
                None => listed = false,
            },
            Some(None) => *shown = None,
            None => {}
        }
    }
    listed
}

/// The pictures a plugin lists, each by its path, as the ids they are given.
pub(super) type PictureIds = Arc<BTreeMap<String, String>>;

/// What a plugin is shown of one name, with what is made of it so far.
fn asked(spot: &Spot, was: &Was, now: &Look) -> Value {
    let person = &was.person;
    let name = person.name.as_deref().unwrap_or(&person.username);
    match spot {
        Spot::User(id) => json!({
            "id": id,
            "username": person.username,
            "name": now.name.as_deref().unwrap_or(name),
            "avatar": now.pictures.avatar,
            "banner": now.pictures.banner,
            "bot": person.bot,
        }),
        Spot::Member(guild, user) => json!({
            "userId": user,
            "guildId": guild,
            "username": person.username,
            "name": name,
            "nick": now.name,
            "avatar": now.pictures.avatar,
            "banner": now.pictures.banner,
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
        let mut names: Vec<(Spot, Was, Look)> = (names.into_iter())
            .map(|(spot, was)| {
                let now = was.look(&spot);
                (spot, was, now)
            })
            .collect();
        let plugins = self.namers().await;
        let mut complete = !plugins.is_empty();
        for (plugin, pictures) in plugins {
            let mut plugin = plugin.lock().await;
            let mut unlisted = false;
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
                        unlisted |= !apply(spot, now, change, &pictures);
                    }
                }
            }
            if unlisted {
                warn!(
                    plugin = %plugin.manifest_name(),
                    "Set a picture that its manifest does not list in `images`"
                );
            }
        }
        let answers = (names.into_iter())
            .map(|(spot, was, now)| (spot, (was, now)))
            .collect();
        (answers, complete)
    }

    /// The running plugins that have a say in names, with their pictures.
    async fn namers(&self) -> Vec<(Arc<Mutex<PluginInstance>>, PictureIds)> {
        let plugins = self.plugins.read().await;
        (plugins.iter())
            .filter(|slot| slot.views_names)
            .map(|slot| (slot.instance.clone(), slot.pictures.clone()))
            .collect()
    }

    /// Read and keep the pictures `plugin` lists. One that cannot be read
    /// leaves it without any.
    pub(super) fn pictures_of(&self, plugin: &LoadedPlugin) -> PictureIds {
        let images = match package::images(&plugin.path, &plugin.manifest) {
            Ok(images) => images,
            Err(e) => {
                warn!(plugin = %plugin.manifest.name, "Its pictures are not shown: {e}");
                return PictureIds::default();
            }
        };
        let held = images.into_iter().filter_map(|(path, content)| {
            let id = self.names.hold(content);
            if id.is_none() {
                warn!(plugin = %plugin.manifest.name, "No room for one more picture: {path}");
            }
            Some((path, id?))
        });
        Arc::new(held.collect())
    }

    /// The answer to a request for a picture of a plugin's, which Discord does
    /// not have and is not asked for; `None` for any other request.
    pub(super) fn picture_answer(&self, req: &RestRequest) -> Option<RestResponse> {
        let host = req.host.split(':').next().unwrap_or_default();
        if !host.eq_ignore_ascii_case("cdn.discordapp.com") {
            return None;
        }
        let path = req.uri.split('?').next().unwrap_or_default();
        let id = picture_asked(path)?;
        let mut headers = HeaderMap::new();
        let (status, reason, body) = match self.names.picture(id) {
            Some(content) => {
                headers.insert(CONTENT_TYPE, HeaderValue::from_static("image/png"));
                (200, "OK", content.to_vec())
            }
            None => (404, "Not Found", Vec::new()),
        };
        Some(RestResponse {
            status,
            reason: reason.to_string(),
            headers,
            body,
        })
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
        let profile = matches!(segments[..], ["", "api", _, "users", _, "profile"]);
        let real = PROFILE_BANNERS.map(|(named, _)| answer[named]["banner"].clone());
        if !self.view_names(&mut answer, guild).await {
            return None;
        }
        if profile {
            for ((named, again), real) in PROFILE_BANNERS.into_iter().zip(real) {
                let shown = answer[named]["banner"].clone();
                let again = answer.get_mut(again).and_then(Value::as_object_mut);
                if let Some(again) = again.filter(|_| shown != real) {
                    again.insert("banner".to_string(), shown);
                }
            }
        }
        Some(answer.to_string().into_bytes())
    }
}
