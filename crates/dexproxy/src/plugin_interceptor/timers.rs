//! Calls the plugins whose timers are due.

use super::PluginProxyInterceptor;
use std::time::Duration;
use tokio::time::Instant;
use tracing::warn;

/// How long at most until a timer set in the meantime is noticed.
const LOOK: Duration = Duration::from_millis(250);

impl PluginProxyInterceptor {
    /// Run what is due of the plugins' timers, and say when to look again.
    pub async fn run_due_timers(&self) -> Instant {
        let mut next = Instant::now() + LOOK;
        for instance in self.instances(|_| true).await {
            // One that is busy is looked at again soon: it must not hold up
            // the others.
            let Ok(mut plugin) = instance.try_lock() else {
                continue;
            };
            if let Err(e) = plugin.on_timers().await {
                warn!(plugin = %plugin.manifest_name(), "Timer failed: {e}");
            }
            if let Some(due) = plugin.next_timer() {
                next = next.min(due);
            }
        }
        next
    }

    /// Keep running the plugins' timers. Runs until dropped.
    pub async fn run_timers(&self) {
        loop {
            let next = self.run_due_timers().await;
            tokio::time::sleep_until(next).await;
        }
    }
}
