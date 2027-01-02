//! What all plugins of a runtime may use together, memory and time, so that
//! they cannot take the computer, and none takes what the others need.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tracing::warn;
use wasmtime::{ResourceLimiter, StoreLimits, StoreLimitsBuilder};

/// Most memory of the host one plugin may hold, its tables included.
const MAX_PLUGIN_MEMORY: usize = 128 * 1024 * 1024;
/// What an element of a table takes of the host's memory.
const TABLE_ELEMENT: usize = std::mem::size_of::<usize>();

/// The numbers a [`Budget`] holds plugins to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ceilings {
    /// Most memory all plugins together may hold, past what each gets as its
    /// floor.
    pub memory: usize,
    /// What a plugin may hold however much the others do, so that one that
    /// takes much cannot keep another from running.
    pub floor: usize,
    /// How long all plugins together may run within a window before those
    /// that took the most of it wait for the next one.
    pub time: Duration,
    pub window: Duration,
}

impl Default for Ceilings {
    fn default() -> Self {
        Self {
            memory: 512 * 1024 * 1024,
            floor: 48 * 1024 * 1024,
            time: Duration::from_secs(15),
            window: Duration::from_secs(60),
        }
    }
}

/// What the plugins given the same one have used together. Clones share it.
#[derive(Debug, Clone, Default)]
pub struct Budget(Arc<Mutex<Used>>);

#[derive(Debug)]
struct Used {
    ceilings: Ceilings,
    memory: usize,
    /// When the window began.
    since: Instant,
    /// How long each plugin has run within it.
    spent: HashMap<String, Duration>,
}

impl Default for Used {
    fn default() -> Self {
        Self {
            ceilings: Ceilings::default(),
            memory: 0,
            since: Instant::now(),
            spent: HashMap::new(),
        }
    }
}

impl Used {
    /// Forget what was spent in a window that has passed.
    fn turn(&mut self) {
        if self.since.elapsed() >= self.ceilings.window {
            self.since = Instant::now();
            self.spent.clear();
        }
    }

    /// Whether the time is all used up and `plugin` is one that took the most
    /// of it: at least half of what the heaviest did, so that one that takes
    /// much does not have the others wait with it.
    fn over(&self, plugin: &str) -> bool {
        let all: Duration = self.spent.values().sum();
        let own = self.spent.get(plugin).copied().unwrap_or_default();
        let heaviest = self.spent.values().max().copied().unwrap_or_default();
        !own.is_zero() && all >= self.ceilings.time && own.saturating_mul(2) >= heaviest
    }
}

impl Budget {
    pub fn new(ceilings: Ceilings) -> Self {
        let used = Used {
            ceilings,
            ..Used::default()
        };
        Self(Arc::new(Mutex::new(used)))
    }

    fn used(&self) -> MutexGuard<'_, Used> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Memory the plugins hold together.
    pub fn memory_held(&self) -> usize {
        self.used().memory
    }

    /// Count the time `plugin` ran.
    pub(super) fn spend(&self, plugin: &str, took: Duration) {
        let mut used = self.used();
        used.turn();
        let waited = used.over(plugin);
        *used.spent.entry(plugin.to_string()).or_default() += took;
        if !waited && used.over(plugin) {
            warn!(
                "Plugin {plugin} took the most of the plugins' time: it takes no events for a while (the call that ran out the time took {took:.1?})"
            );
        }
    }

    /// Whether `plugin` is to be left alone until the window ends.
    pub(super) fn waits(&self, plugin: &str) -> bool {
        let mut used = self.used();
        used.turn();
        used.over(plugin)
    }
}

/// One plugin instance's hold on the budget: the limits of its store. What it
/// holds is given back when the store goes.
pub(super) struct Limits {
    own: StoreLimits,
    budget: Budget,
    held: usize,
    /// What the last growth added, taken back if it then fails.
    last: usize,
}

impl Limits {
    pub(super) fn new(budget: Budget) -> Self {
        let own = StoreLimitsBuilder::new()
            .memory_size(MAX_PLUGIN_MEMORY)
            .build();
        Self {
            own,
            budget,
            held: 0,
            last: 0,
        }
    }
}

impl Limits {
    /// Count `by` more bytes as held, if the plugin and the plugins together
    /// may hold them.
    fn take(&mut self, by: usize) -> bool {
        let held = self.held.saturating_add(by);
        let mut used = self.budget.used();
        let all = used.memory.saturating_add(by);
        if held > MAX_PLUGIN_MEMORY || held > used.ceilings.floor && all > used.ceilings.memory {
            return false;
        }
        used.memory = all;
        drop(used);
        (self.held, self.last) = (held, by);
        true
    }

    /// The last growth did not come to be.
    fn give_back(&mut self) {
        let by = std::mem::take(&mut self.last);
        self.held -= by;
        self.budget.used().memory -= by;
    }
}

impl ResourceLimiter for Limits {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.last = 0;
        if !self.own.memory_growing(current, desired, maximum)? {
            return Ok(false);
        }
        Ok(self.take(desired.saturating_sub(current)))
    }

    fn memory_grow_failed(&mut self, error: wasmtime::Error) -> wasmtime::Result<()> {
        self.give_back();
        self.own.memory_grow_failed(error)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.last = 0;
        if !self.own.table_growing(current, desired, maximum)? {
            return Ok(false);
        }
        let by = desired.saturating_sub(current);
        Ok(self.take(by.saturating_mul(TABLE_ELEMENT)))
    }

    fn table_grow_failed(&mut self, error: wasmtime::Error) -> wasmtime::Result<()> {
        self.give_back();
        self.own.table_grow_failed(error)
    }

    fn instances(&self) -> usize {
        self.own.instances()
    }

    fn tables(&self) -> usize {
        self.own.tables()
    }

    fn memories(&self) -> usize {
        self.own.memories()
    }
}

impl Drop for Limits {
    fn drop(&mut self) {
        self.budget.used().memory -= self.held;
    }
}
