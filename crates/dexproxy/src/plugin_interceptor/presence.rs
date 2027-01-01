//! Asks the plugins about the user's presence as it goes out, and again when
//! what they make of it may have changed.

use super::{PluginProxyInterceptor, Slot};
use crate::presence::PresenceFrame;
use std::time::Duration;
use tokio::time::Instant;
use tracing::error;

/// Least time from one presence to the next that Dexcord sends of itself:
/// Discord limits how often a client may.
const APART: Duration = Duration::from_secs(5);

/// The presence of the session, as Discord gave it and as it went out.
#[derive(Default)]
pub(super) struct LastPresence {
    /// What Discord last sent, before any plugin; `None` before it has.
    original: Option<String>,
    sent: String,
    at: Option<Instant>,
    /// The plugins that had a say in `sent`.
    asked: Vec<String>,
    /// The plugins are to be asked again.
    stale: bool,
    /// `sent` is Dexcord's making: the client would not send it again.
    own: bool,
    /// `sent` may not have arrived, so it is sent again though it is the same.
    unsure: bool,
}

fn presents(slot: &Slot) -> bool {
    slot.changes_presence
}

impl PluginProxyInterceptor {
    /// What is to go out for the presence `original` of Discord's.
    pub(super) async fn presence_out(&self, original: &str) -> String {
        let mut last = self.presence.lock().await;
        last.original = Some(original.to_string());
        self.ask_about_presence(&mut last).await;
        last.own = last.sent != original;
        last.unsure = false;
        last.sent.clone()
    }

    /// A new session starts with no presence but Discord's next one.
    pub(super) async fn forget_presence(&self) {
        *self.presence.lock().await = LastPresence::default();
    }

    /// The client goes on with its session on a new connection, and what was
    /// sent on the old one may be lost with it.
    pub(super) async fn presence_may_be_lost(&self) {
        let mut last = self.presence.lock().await;
        last.unsure = last.own;
    }

    /// The plugins were changed: what one that went had added has to go too.
    pub(super) async fn presence_is_stale(&self) {
        self.presence.lock().await.stale = true;
    }

    /// The presence to send now because a plugin asked for it, or because one
    /// came, went or failed since the last.
    pub(super) async fn presence_due(&self) -> Option<String> {
        let mut last = self.presence.lock().await;
        last.original.as_ref()?;
        let mut asked = Vec::new();
        let mut waits = false;
        for instance in self.instances(presents).await {
            // A busy one is looked at the next time.
            let mut plugin = instance.try_lock().ok()?;
            last.stale |= plugin.take_presence_refresh();
            if plugin.takes_presence_send() {
                waits |= plugin.waits();
                asked.push(plugin.manifest_name().to_string());
            }
        }
        last.stale |= last.unsure || asked != last.asked;
        let too_soon = last.at.is_some_and(|at| at.elapsed() < APART);
        // Without one that is out of time, what it added would go and come back.
        if !last.stale || too_soon || waits {
            return None;
        }
        let before = last.sent.clone();
        self.ask_about_presence(&mut last).await;
        if last.sent == before && !std::mem::take(&mut last.unsure) {
            return None;
        }
        last.own = true;
        last.unsure = false;
        Some(last.sent.clone())
    }

    async fn ask_about_presence(&self, last: &mut LastPresence) {
        let Some(original) = last.original.clone() else {
            return;
        };
        last.at = Some(Instant::now());
        last.stale = false;
        last.asked.clear();
        let Some(mut frame) = PresenceFrame::read(&original) else {
            last.sent = original;
            return;
        };
        for instance in self.instances(presents).await {
            let mut plugin = instance.lock().await;
            if !plugin.takes_presence_send() {
                continue;
            }
            last.asked.push(plugin.manifest_name().to_string());
            if plugin.waits() {
                last.stale = true;
                continue;
            }
            match plugin.on_presence_send(&frame.shown()).await {
                Ok(changes) => frame.apply(changes),
                Err(e) => {
                    error!(
                        plugin = %plugin.manifest_name(),
                        "Plugin error on the presence being sent: {e}"
                    );
                    // What it would have hidden is seen now: ask it again.
                    last.stale = true;
                }
            }
            // Asked for by the handler itself, it would never end.
            plugin.take_presence_refresh();
        }
        last.sent = frame.into_changed().unwrap_or(original);
    }
}
