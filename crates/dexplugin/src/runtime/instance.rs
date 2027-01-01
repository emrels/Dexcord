//! One running plugin: calling it within its budget and replacing it after a
//! failed call.

use super::budget::Limits;
use super::{save_storage, start, PluginState};
use super::{GATEWAY_MESSAGE_EXPORT, UI_EVENT_EXPORT};
use crate::capability::Capability;
use crate::manifest::PluginManifest;
use crate::script::Script;
use dexcore::scene::Scene;
use dexcore::{DexError, DexResult};
use std::collections::HashMap;
use std::time::Instant;
use tracing::{error, warn};
use wasmtime::component::{Component, Linker};
use wasmtime::Store;

/// Extra fuel for every byte of an event, so that a large body does not exhaust
/// the budget of a plugin that only has to read it.
const FUEL_PER_BYTE: u64 = 500;
/// Most fuel an event's size can add, so that a looping plugin still ends soon.
const MAX_EXTRA_FUEL: u64 = 2_000_000_000;

/// Failed calls in a row after which a plugin is no longer restarted.
pub(super) const MAX_FAILURES: u32 = 3;

/// Running plugin instance.
pub struct PluginInstance {
    pub(super) store: Store<PluginState>,
    pub(super) instance: wasmtime::component::Instance,
    pub(super) component: Component,
    pub(super) linker: Linker<PluginState>,
    pub(super) fuel_limit: u64,
    /// Failed calls since the last successful one. A trap poisons the
    /// instance, so the next call starts a new one.
    pub(super) failures: u32,
    /// The instance can take no more calls: the next one starts a new one.
    pub(super) poisoned: bool,
    /// It was told that it is being stopped: it takes no more events.
    pub(super) stopped: bool,
}

impl std::fmt::Debug for PluginInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginInstance")
            .field("plugin", &self.store.data().manifest.name)
            .field("fuel_limit", &self.fuel_limit)
            .finish_non_exhaustive()
    }
}

impl PluginInstance {
    /// Get a typed function exported by the plugin.
    pub fn get_func<Params, Results>(
        &mut self,
        func_name: &str,
    ) -> DexResult<wasmtime::component::TypedFunc<Params, Results>>
    where
        Params: wasmtime::component::ComponentNamedList + wasmtime::component::Lower,
        Results: wasmtime::component::ComponentNamedList + wasmtime::component::Lift,
    {
        self.instance
            .get_typed_func(&mut self.store, func_name)
            .map_err(|e| DexError::plugin(format!("Function '{func_name}' not found: {e:#}")))
    }

    /// Whether the plugin's manifest asks for `capability`.
    pub fn has_capability(&self, capability: Capability) -> bool {
        self.store
            .data()
            .manifest
            .capabilities
            .contains(&capability)
    }

    /// Whether it has run for more than its share of what all plugins may,
    /// and is to be left alone for a while.
    pub fn waits(&self) -> bool {
        let state = self.store.data();
        state.budget.waits(&state.manifest.name)
    }

    /// Whether the plugin takes calls to a function with the given name.
    pub fn has_export(&mut self, func_name: &str) -> bool {
        // A stopped plugin takes no more events, one that waits none for now.
        if self.failures >= MAX_FAILURES || self.stopped || self.waits() {
            return false;
        }
        if let Some(script) = &self.store.data().script {
            return match func_name {
                GATEWAY_MESSAGE_EXPORT => script.hears_gateway(),
                UI_EVENT_EXPORT => script.has_interface(),
                _ => false,
            };
        }
        self.instance.get_func(&mut self.store, func_name).is_some()
    }

    /// Call an exported function and trap-isolate the result.
    ///
    /// The fuel budget is reset before every call so one slow event cannot
    /// starve the next one.
    pub async fn call<Params, Results>(
        &mut self,
        func_name: &str,
        params: Params,
    ) -> DexResult<Results>
    where
        Params: wasmtime::component::ComponentNamedList + wasmtime::component::Lower + Send + Sync,
        Results: wasmtime::component::ComponentNamedList
            + wasmtime::component::Lift
            + Send
            + Sync
            + 'static,
    {
        self.call_sized(func_name, params, 0).await
    }

    /// [`Self::call`] for an event carrying `bytes` of data.
    pub(super) async fn call_sized<Params, Results>(
        &mut self,
        func_name: &str,
        params: Params,
        bytes: usize,
    ) -> DexResult<Results>
    where
        Params: wasmtime::component::ComponentNamedList + wasmtime::component::Lower + Send + Sync,
        Results: wasmtime::component::ComponentNamedList
            + wasmtime::component::Lift
            + Send
            + Sync
            + 'static,
    {
        let plugin = self.store.data().manifest.name.clone();
        if self.failures >= MAX_FAILURES {
            return Err(DexError::plugin(format!(
                "Plugin '{plugin}' is stopped after {MAX_FAILURES} failures in a row"
            )));
        }
        if self.poisoned {
            self.restart().await?;
        }
        let extra = (bytes as u64)
            .saturating_mul(FUEL_PER_BYTE)
            .min(MAX_EXTRA_FUEL);
        self.store
            .set_fuel(self.fuel_limit.saturating_add(extra))
            .map_err(|e| DexError::plugin(format!("Failed to refuel plugin: {e}")))?;
        let func = self.get_func::<Params, Results>(func_name)?;

        let budget = self.store.data().budget.clone();
        let began = Instant::now();
        let called = func.call_async(&mut self.store, params).await;
        save_storage(&self.store);
        // The component model requires this after every successful call. It
        // runs the plugin's code too, so its time counts.
        let returned = match &called {
            Ok(_) => func.post_return_async(&mut self.store).await,
            Err(_) => Ok(()),
        };
        budget.spend(&plugin, began.elapsed());
        let result = match called {
            Ok(result) => result,
            Err(e) => {
                self.poison();
                if self.failures == MAX_FAILURES {
                    error!(plugin = %plugin, "Plugin stopped after repeated failures");
                    // Its buttons would no longer answer.
                    self.store.data().scene.set(Scene::default());
                }
                return Err(DexError::plugin(format!(
                    "Plugin '{plugin}' trapped in '{func_name}': {e:#}"
                )));
            }
        };

        // Errors here mean the instance is poisoned, so surface them.
        returned.map_err(|e| {
            self.poison();
            DexError::plugin(format!(
                "Plugin '{plugin}' failed post-return for '{func_name}': {e:#}"
            ))
        })?;

        self.failures = 0;
        Ok(result)
    }

    /// Count a failed call, after which the instance can take no other.
    fn poison(&mut self) {
        self.failures += 1;
        self.poisoned = true;
        if let Some(script) = self.store.data_mut().script.as_mut() {
            script.timers.failed();
            // It starts over, and may make something else of it.
            script.refresh_presence = true;
        }
    }

    /// Replace a poisoned instance, keeping its settings and storage.
    pub(super) async fn restart(&mut self) -> DexResult<()> {
        let old = self.store.data();
        let state = PluginState {
            for_author: old.for_author,
            kept_log: old.kept_log.clone(),
            manifest: old.manifest.clone(),
            capabilities: old.capabilities.clone(),
            settings: old.settings.clone(),
            storage: old.storage.clone(),
            scene: old.scene.clone(),
            script: old.script.as_ref().map(Script::fresh),
            limits: Limits::new(old.budget.clone()),
            budget: old.budget.clone(),
        };
        // `init` draws it again.
        state.scene.set(Scene::default());
        let engine = self.store.engine().clone();
        let budget = state.budget.clone();
        let plugin = state.manifest.name.clone();
        let began = Instant::now();
        let started = start(
            &engine,
            &self.component,
            &self.linker,
            state,
            self.fuel_limit,
        )
        .await;
        budget.spend(&plugin, began.elapsed());
        match started {
            Ok((store, instance)) => {
                warn!(plugin = %self.manifest_name(), "Restarted a plugin");
                (self.store, self.instance) = (store, instance);
                self.poisoned = false;
                Ok(())
            }
            Err(e) => {
                self.failures += 1;
                Err(e)
            }
        }
    }

    /// Read the plugin's current settings.
    pub fn settings(&self) -> HashMap<String, String> {
        self.store.data().settings_snapshot()
    }

    /// What a script logged so far, in a runtime [for its
    /// author](super::RuntimeOptions::for_author); empty in any other.
    pub fn kept_log(&self) -> &[String] {
        &self.store.data().kept_log
    }

    /// Read the plugin's current storage.
    pub fn storage(&self) -> HashMap<String, String> {
        self.store.data().storage_snapshot()
    }

    /// Fuel remaining for the next call.
    pub fn fuel_remaining(&mut self) -> DexResult<u64> {
        self.store
            .get_fuel()
            .map_err(|e| DexError::plugin(format!("Failed to read fuel: {e}")))
    }

    /// Reset the fuel budget, e.g. between proxy events.
    pub fn refuel(&mut self) -> DexResult<()> {
        self.store
            .set_fuel(self.fuel_limit)
            .map_err(|e| DexError::plugin(format!("Failed to refuel plugin: {e}")))
    }

    /// The manifest it was started from.
    pub fn manifest(&self) -> &PluginManifest {
        &self.store.data().manifest
    }

    /// Get the plugin's manifest name.
    pub fn manifest_name(&self) -> &str {
        &self.store.data().manifest.name
    }
}
