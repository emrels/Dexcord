//! The user's status and activities, as they sit in the Gateway message Discord
//! sends to have others see them.

use dexplugin::runtime::{Activity, ActivityKind, Presence, PresenceChanges};
use serde_json::{json, Value};

/// The `op` of a client's Gateway message, if it is one of those with a bearing
/// on presence.
pub(crate) fn client_op(text: &str) -> Option<u64> {
    #[derive(serde::Deserialize)]
    struct Frame {
        op: u64,
    }
    serde_json::from_str::<Frame>(text).ok().map(|f| f.op)
}

/// Signs a new session in.
pub(crate) const IDENTIFY: u64 = 2;
/// Goes on with a session on a new connection.
pub(crate) const RESUME: u64 = 6;
/// Says what others are to see.
pub(crate) const PRESENCE: u64 = 3;

/// A presence on its way out.
pub(crate) struct PresenceFrame {
    frame: Value,
    changed: bool,
}

impl PresenceFrame {
    /// `None` when `text` is no presence that can be read.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let frame: Value = serde_json::from_str(text).ok()?;
        let data = &frame["d"];
        let readable =
            frame["op"] == PRESENCE && data["status"].is_string() && data["activities"].is_array();
        readable.then_some(Self {
            frame,
            changed: false,
        })
    }

    fn activities(&self) -> &[Value] {
        self.frame["d"]["activities"]
            .as_array()
            .map_or(&[], Vec::as_slice)
    }

    /// What of it a plugin is shown.
    pub(crate) fn shown(&self) -> Presence {
        let text = |value: &Value| value.as_str().map(str::to_string);
        Presence {
            status: text(&self.frame["d"]["status"]).unwrap_or_default(),
            activities: (self.activities().iter())
                .map(|activity| Activity {
                    kind: match activity["type"].as_u64() {
                        Some(0) => ActivityKind::Playing,
                        Some(2) => ActivityKind::Listening,
                        Some(3) => ActivityKind::Watching,
                        Some(5) => ActivityKind::Competing,
                        _ => ActivityKind::Other,
                    },
                    name: text(&activity["name"]).unwrap_or_default(),
                    details: text(&activity["details"]),
                    state: text(&activity["state"]),
                    started_at: activity["timestamps"]["start"].as_u64(),
                })
                .collect(),
        }
    }

    pub(crate) fn apply(&mut self, changes: PresenceChanges) {
        if changes == PresenceChanges::default() {
            return;
        }
        self.changed = true;
        let mut activities: Vec<Value> = (self.activities().iter().enumerate())
            .filter(|(at, _)| !changes.removed.contains(at))
            .map(|(_, activity)| activity.clone())
            .collect();
        activities.extend(changes.added.into_iter().map(written));
        self.frame["d"]["activities"] = Value::Array(activities);
        if let Some(status) = changes.status {
            self.frame["d"]["status"] = json!(status);
        }
    }

    /// The message to send, or `None` if it is still what it was.
    pub(crate) fn into_changed(self) -> Option<String> {
        self.changed.then(|| self.frame.to_string())
    }
}

/// An activity as Discord writes one.
fn written(activity: Activity) -> Value {
    let kind = match activity.kind {
        ActivityKind::Playing | ActivityKind::Other => 0,
        ActivityKind::Listening => 2,
        ActivityKind::Watching => 3,
        ActivityKind::Competing => 5,
    };
    let mut written = json!({ "type": kind, "name": activity.name });
    if let Some(details) = activity.details {
        written["details"] = json!(details);
    }
    if let Some(state) = activity.state {
        written["state"] = json!(state);
    }
    if let Some(start) = activity.started_at {
        written["timestamps"] = json!({ "start": start });
    }
    written
}
