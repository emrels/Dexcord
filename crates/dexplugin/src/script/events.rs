//! A Gateway frame as the events the table in [`crate::api`] makes of it.

use crate::api::{self, Event, Source};
use crate::history::SharedHistory;
use serde_json::Value;

/// A frame that tells of something a script wants to hear.
pub(crate) struct GatewayEvent {
    frame: Value,
    pub(crate) event: &'static Event,
}

impl GatewayEvent {
    /// `payload` as one of the events `wanted` asks for.
    pub(crate) fn parse(payload: &str, wanted: impl Fn(&str) -> bool) -> Option<Self> {
        // Most frames are about something else; do not parse those.
        let named = |event: &Event| {
            frames(event).iter().any(|kind| payload.contains(kind)) && wanted(event.name)
        };
        if !api::EVENTS.iter().any(named) {
            return None;
        }
        let frame: Value = serde_json::from_str(payload).ok()?;
        let kind = frame["t"].as_str()?;
        let event = api::EVENTS
            .iter()
            .find(|event| frames(event).contains(&kind) && wanted(event.name))?;
        Some(Self { frame, event })
    }

    /// What handlers are given: once for each thing the frame is about, with
    /// that thing's id.
    pub(crate) fn told(&self) -> Vec<(String, Value)> {
        match self.event.source {
            Source::Gateway { read, .. } => read(&self.frame["d"]),
            Source::Outgoing | Source::View | Source::Dexcord => Vec::new(),
        }
    }

    /// Add to what handlers are given of the message `id` what it was before
    /// this frame, where that is known.
    pub(crate) fn recall(&self, id: &str, told: &mut Value, history: &SharedHistory) {
        let (field, guild) = match self.event.name {
            "messageDelete" => ("message", told.get("guildId")),
            "messageUpdate" => ("before", told.pointer("/message/guildId")),
            _ => return,
        };
        let Some(mut was) = history.get(id) else {
            return;
        };
        // A channel's history does not name the server; the frame does.
        if let Some(guild) = guild {
            was["guildId"] = guild.clone();
        }
        told[field] = was;
    }

    /// Whether a handler may answer that what it is told of is to stay.
    pub(crate) fn keeps(&self) -> bool {
        matches!(self.event.source, Source::Gateway { keeps: true, .. })
    }
}

/// Whether scripts are told of `payload` before the directory takes it in, so
/// that their lookups still give what it takes away: a removal, or a voice
/// state, which says where someone now is and not where they were.
pub fn told_first(payload: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct Frame {
        t: Option<String>,
    }
    serde_json::from_str::<Frame>(payload).is_ok_and(|frame| {
        frame.t.is_some_and(|kind| {
            kind.ends_with("_DELETE")
                || kind.ends_with("_REMOVE")
                || kind == "VOICE_STATE_UPDATE"
                || kind == "PASSIVE_UPDATE_V2"
        })
    })
}

/// `payload`, a frame telling of deletions, without the messages of `kept`;
/// empty when it has nothing left to say.
pub fn without_kept(payload: &str, kept: &[String]) -> String {
    let is_kept = |id: &Value| id.as_str().is_some_and(|id| kept.iter().any(|k| k == id));
    let frame = (!kept.is_empty()).then(|| serde_json::from_str::<Value>(payload));
    let Some(Ok(mut frame)) = frame else {
        return payload.to_string();
    };
    let Some(data) = frame.get_mut("d") else {
        return payload.to_string();
    };
    if data.get("id").is_some_and(is_kept) {
        return String::new();
    }
    let Some(ids) = data.get_mut("ids").and_then(Value::as_array_mut) else {
        return payload.to_string();
    };
    let told = ids.len();
    ids.retain(|id| !is_kept(id));
    match ids.len() {
        0 => String::new(),
        left if left == told => payload.to_string(),
        _ => frame.to_string(),
    }
}

/// The frame types an event comes from.
fn frames(event: &Event) -> &'static [&'static str] {
    match event.source {
        Source::Gateway { frames, .. } => frames,
        Source::Outgoing | Source::View | Source::Dexcord => &[],
    }
}
