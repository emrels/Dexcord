//! Sign-ins, while a plugin is to know of servers. The client names the
//! versions of those it has cached, and the server then leaves out what they
//! hold: names, roles, channels. A sign-in that names none is told everything,
//! as the client is on its first start.
//!
//! A new session can also be wanted for its own sake, to have the client given
//! everything again: then its sign-in goes as it is.

use crate::intercept::{FullState, ProxyInterceptor};
use crate::presence::{client_op, IDENTIFY, RESUME};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

/// What the server says when a session cannot be gone on with: the client then
/// signs in anew on the same connection.
const INVALID_SESSION: &str = r#"{"t":null,"s":null,"op":9,"d":false}"#;

/// What to make of a frame the client sends.
pub(crate) enum Outbound {
    /// Take this to the server.
    Send(Message),
    /// Answer the client with this; the server is not told.
    Answer(&'static str),
}

pub(crate) async fn outbound(msg: Message, interceptor: &dyn ProxyInterceptor) -> Outbound {
    let Message::Text(text) = &msg else {
        return Outbound::Send(msg);
    };
    let op = client_op(text);
    if !matches!(op, Some(IDENTIFY | RESUME)) {
        return Outbound::Send(msg);
    }
    let state = interceptor.full_state().await;
    match (op, state) {
        (_, FullState::NotWanted) => Outbound::Send(msg),
        // Marked before the sign-in that follows: a client that resumes again
        // instead is let through.
        (Some(RESUME), FullState::Unasked | FullState::Renew) => {
            interceptor.asked_full_state();
            Outbound::Answer(INVALID_SESSION)
        }
        (Some(IDENTIFY), FullState::Renew) => {
            interceptor.asked_full_state();
            Outbound::Send(msg)
        }
        (Some(IDENTIFY), _) => {
            interceptor.asked_full_state();
            Outbound::Send(cache_unnamed(text).map_or(msg, Message::Text))
        }
        _ => Outbound::Send(msg),
    }
}

/// The sign-in in `text` naming no cached server; `None` where it names none.
/// It holds the token: nothing of it is kept or logged.
fn cache_unnamed(text: &str) -> Option<String> {
    let mut frame: Value = serde_json::from_str(text).ok()?;
    let versions = frame["d"]["client_state"].get_mut("guild_versions")?;
    if versions.as_object()?.is_empty() {
        return None;
    }
    *versions = json!({});
    Some(frame.to_string())
}
