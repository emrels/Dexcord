//! What a script is shown of the user's presence on its way out, and what it
//! may make of it.

use super::MAX_MESSAGE;
use serde::{Deserialize, Serialize};

/// Most activities one plugin may add.
const MOST: usize = 4;
/// Longest text of an activity, in characters.
const LONGEST: usize = 128;

/// The status and the activities others are to see.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Presence {
    pub status: String,
    pub activities: Vec<Activity>,
}

/// What others are told the user is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Activity {
    #[serde(rename = "type")]
    pub kind: ActivityKind,
    pub name: String,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    /// Milliseconds since 1970.
    #[serde(default)]
    pub started_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityKind {
    Playing,
    Listening,
    Watching,
    Competing,
    /// One a plugin is shown but cannot add.
    #[serde(skip_deserializing)]
    Other,
}

/// A status a script may set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Online,
    Idle,
    Dnd,
    Invisible,
}

/// What a script makes of a [`Presence`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PresenceChanges {
    pub status: Option<Status>,
    /// Which of the activities shown go, by their place.
    pub removed: Vec<usize>,
    pub added: Vec<Activity>,
}

/// Read a script's answer to `presenceSend`; `None` for one that cannot be read
/// or asks for what is not allowed.
pub(crate) fn changes(answer: &str) -> Option<PresenceChanges> {
    if answer.len() > MAX_MESSAGE {
        return None;
    }
    let changes: PresenceChanges = serde_json::from_str(answer).ok()?;
    let fits = |text: &String| {
        !text.trim().is_empty()
            && text.chars().count() <= LONGEST
            && !text.chars().any(char::is_control)
    };
    let allowed = changes.added.len() <= MOST
        && (changes.added.iter()).all(|activity| {
            fits(&activity.name)
                && activity.details.iter().all(fits)
                && activity.state.iter().all(fits)
        });
    allowed.then_some(changes)
}
