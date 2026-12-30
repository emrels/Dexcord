//! The timers a script has set, and when it is to be called for them.

use std::collections::BTreeMap;
use std::time::Duration;
use tokio::time::Instant;

/// Most timers of one plugin at once.
const MOST: usize = 16;
/// Shortest and longest time a timer can be set to, in milliseconds.
const SHORTEST: f64 = 1000.0;
const LONGEST: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
/// Least time between two calls of one plugin for its timers.
const APART: Duration = Duration::from_secs(1);

/// One plugin's timers, by the number the engine gave each.
#[derive(Debug, Clone, Default)]
pub(crate) struct Timers {
    set: BTreeMap<u64, Timer>,
    /// When the plugin was last called for them.
    called: Option<Instant>,
}

#[derive(Debug, Clone)]
struct Timer {
    due: Instant,
    /// The time between two runs of one that repeats.
    every: Option<Duration>,
}

impl Timers {
    pub(crate) fn add(&mut self, id: u64, ms: Option<f64>, repeat: bool) -> Result<(), String> {
        let ms = ms
            .filter(|ms| (SHORTEST..=LONGEST).contains(ms))
            .ok_or("a timer takes from 1000 to 86400000 milliseconds")?;
        if !self.set.contains_key(&id) && self.set.len() >= MOST {
            return Err("a plugin has at most 16 timers at once".to_string());
        }
        let after = Duration::from_secs_f64(ms / 1000.0);
        let timer = Timer {
            due: Instant::now() + after,
            every: repeat.then_some(after),
        };
        self.set.insert(id, timer);
        Ok(())
    }

    pub(crate) fn remove(&mut self, id: u64) {
        self.set.remove(&id);
    }

    /// When the plugin next is to be called.
    pub(crate) fn next(&self) -> Option<Instant> {
        let due = self.set.values().map(|timer| timer.due).min()?;
        Some(self.called.map_or(due, |at| due.max(at + APART)))
    }

    /// When a plugin that used timers and failed is to be started over: its
    /// timers may have gone with the call that failed.
    pub(crate) fn again(&self) -> Option<Instant> {
        self.next().or_else(|| Some(self.called? + APART))
    }

    /// Note that the plugin is being called for its timers now.
    pub(crate) fn mark(&mut self) {
        self.called = Some(Instant::now());
    }

    /// The timers to run now, if it is time for a call: those that are due.
    /// One that repeats is set again; ticks that were missed are not made up.
    pub(crate) fn take_due(&mut self) -> Vec<u64> {
        let now = Instant::now();
        if self.next().is_none_or(|next| next > now) {
            return Vec::new();
        }
        let mut due = Vec::new();
        self.set.retain(|id, timer| {
            if timer.due > now {
                return true;
            }
            due.push((timer.due, *id));
            let Some(every) = timer.every else {
                return false;
            };
            timer.due += every;
            if timer.due <= now {
                timer.due = now + every;
            }
            true
        });
        self.called = Some(now);
        // In the order they fell due.
        due.sort();
        due.into_iter().map(|(_, id)| id).collect()
    }
}
