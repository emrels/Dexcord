//! Plugin proxy interceptor that bridges proxy hooks to script plugins.

mod directory;
mod marked;
mod merge;
mod name_view;
mod names;
mod originals;
mod presence;
mod timers;
mod traffic;
mod view;

use dexcore::scene::{PluginScene, UiEvent};
use dexcore::DexResult;
use dexplugin::capability::{Capability, CapabilitySet, Permission};
use dexplugin::directory::SharedDirectory;
use dexplugin::history::SharedHistory;
use dexplugin::manifest::{LoadedPlugin, PluginManifest};
use dexplugin::permission;
use dexplugin::runtime::{
    Budget, PluginInstance, PluginRuntime, RuntimeOptions, SharedDevice, SharedScene,
};
use dexplugin::storage::PluginStorages;
use directory::asks_directory;
use presence::LastPresence;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{Mutex, OwnedMutexGuard, RwLock};
use tracing::{debug, error, warn};

/// Bridge between the proxy layer and the plugin runtime.
///
/// Holds the started plugins and tells them of the events and drafts that the
/// traffic is made of.
pub struct PluginProxyInterceptor {
    /// The running plugin instances.
    plugins: RwLock<Vec<Slot>>,
    /// What script plugins store, kept across their restarts.
    storages: PluginStorages,
    /// What all of them may use together, however often they are replaced.
    budget: Budget,
    /// What others see of the user, in which plugins may have a say.
    presence: Mutex<LastPresence>,
    /// What the server has told of servers and people, while a plugin may ask.
    directory: SharedDirectory,
    directory_wanted: AtomicBool,
    /// Whether a session was signed in to be told everything since that began.
    directory_asked: AtomicBool,
    /// The messages lately given to the client, while a plugin may read them.
    history: SharedHistory,
    /// What messages the client shows otherwise really say.
    originals: originals::Originals,
    /// The names the client is shown people by.
    names: names::Names,
    /// Whether the plugins that name people changed and the client's session
    /// is to be signed in anew, for it to be given every name again.
    renew_session: AtomicBool,
    /// What does on this computer what a press asks for.
    device: Option<SharedDevice>,
}

/// One running plugin.
#[derive(Clone)]
struct Slot {
    instance: Arc<Mutex<PluginInstance>>,
    name: String,
    scene: SharedScene,
    /// Whether it may see Gateway messages.
    reads_gateway: bool,
    /// Whether it may read messages.
    reads_messages: bool,
    /// Whether it may have a say in how messages look.
    views_messages: bool,
    /// Whether it may have a say in the names people are shown by.
    views_names: bool,
    /// The pictures it may show people with.
    pictures: name_view::PictureIds,
    /// Whether REST requests concern it: it may see or block some.
    reads_rest: bool,
    /// Whether it may have a say in what others see of the user.
    changes_presence: bool,
    /// Whether it may ask about servers and people.
    asks_directory: bool,
    /// What it was started from; `None` for one handed in as an instance.
    origin: Option<Arc<Origin>>,
    /// What it was last to be replaced by and would not start: that is not
    /// tried again, and it is not told to stop for it again.
    rejected: Option<Arc<Origin>>,
}

#[derive(PartialEq)]
struct Origin {
    code: Vec<u8>,
    /// What a script can import.
    modules: BTreeMap<String, Vec<u8>>,
    settings: HashMap<String, String>,
    capabilities: Vec<Capability>,
    permissions: Vec<Permission>,
    /// What a script is told of itself: a change starts it again.
    told: serde_json::Value,
    pictures: name_view::PictureIds,
}

impl Origin {
    /// Whether this holds nothing that `other` does not.
    fn within(&self, other: &Origin) -> bool {
        (self.capabilities.iter()).all(|c| other.capabilities.contains(c))
            && (self.permissions.iter()).all(|p| permission::allows(&other.permissions, *p))
    }
}

impl PluginProxyInterceptor {
    /// Create a new interceptor with no plugins.
    pub fn new() -> Self {
        Self {
            plugins: RwLock::new(Vec::new()),
            storages: PluginStorages::default(),
            budget: Budget::default(),
            presence: Mutex::default(),
            directory: SharedDirectory::default(),
            directory_wanted: AtomicBool::new(false),
            directory_asked: AtomicBool::new(false),
            history: SharedHistory::default(),
            originals: originals::Originals::default(),
            names: names::Names::default(),
            renew_session: AtomicBool::new(false),
            device: None,
        }
    }

    /// Keep what script plugins store in their folders instead of in memory
    /// only. Call before [`Self::sync`].
    pub fn with_storage_on_disk(mut self) -> Self {
        self.storages = PluginStorages::on_disk();
        self
    }

    /// Note in `file` which messages plugins changed: the client keeps them on
    /// disk, and after a restart one is not saved until it was loaded again.
    pub fn noting_changes_in(mut self, file: PathBuf) -> Self {
        self.originals = originals::Originals::noting_in(file);
        self
    }

    /// Let presses have things done on this computer. Call before
    /// [`Self::sync`].
    pub fn with_device(mut self, device: SharedDevice) -> Self {
        self.device = Some(device);
        self
    }

    /// Add a plugin instance to the interceptor.
    pub fn add_plugin(&mut self, instance: PluginInstance) {
        let instance_hears_past = instance.hears_past_messages();
        let slot = Slot {
            reads_gateway: reads_gateway(instance.manifest()),
            reads_messages: reads_messages(instance.manifest()),
            views_messages: views_messages(instance.manifest()),
            views_names: views_names(instance.manifest()),
            pictures: Default::default(),
            changes_presence: changes_presence(instance.manifest()),
            asks_directory: asks_directory(instance.manifest()),
            reads_rest: instance.has_capability(Capability::Rest),
            name: instance.manifest_name().to_string(),
            scene: instance.scene(),
            instance: Arc::new(Mutex::new(instance)),
            origin: None,
            rejected: None,
        };
        if slot.asks_directory {
            *self.directory_wanted.get_mut() = true;
        }
        if slot.views_names {
            self.names_changed();
        }
        if slot.reads_messages && instance_hears_past {
            self.history.set_wanted(true);
        }
        self.plugins.get_mut().push(slot);
    }

    /// The messages plugins are told from: a runtime that is to make instances
    /// for [`Self::add_plugin`] takes this one.
    pub fn history(&self) -> SharedHistory {
        self.history.clone()
    }

    /// Remove a plugin by manifest name.
    pub fn remove_plugin(&mut self, name: &str) -> bool {
        let plugins = self.plugins.get_mut();
        let len_before = plugins.len();
        let named = (plugins.iter()).any(|slot| slot.name == name && slot.views_names);
        plugins.retain(|slot| slot.name != name);
        let removed = plugins.len() < len_before;
        let wanted = plugins.iter().any(|slot| slot.asks_directory);
        let reading = plugins.iter().any(|slot| slot.reads_messages);
        self.want_directory(wanted);
        self.history.set_wanted(reading);
        if named {
            self.names_changed();
        }
        removed
    }

    /// Get names of all loaded plugins.
    pub fn plugin_names(&self) -> Vec<String> {
        self.plugins
            .try_read()
            .map(|plugins| plugins.iter().map(|slot| slot.name.clone()).collect())
            .unwrap_or_default()
    }

    /// Start `plugins`, without native access, and return an interceptor
    /// holding them.
    pub async fn from_plugins(
        plugins: Vec<(LoadedPlugin, HashMap<String, String>)>,
    ) -> DexResult<Self> {
        let interceptor = Self::new();
        interceptor.sync(plugins).await?;
        Ok(interceptor)
    }

    /// Make the running plugins match `wanted`, while traffic flows. A plugin
    /// whose code and settings are unchanged keeps running.
    pub async fn sync(
        &self,
        wanted: Vec<(LoadedPlugin, HashMap<String, String>)>,
    ) -> DexResult<()> {
        let granted = (wanted.iter())
            .map(|(plugin, _)| (plugin.manifest.name.clone(), plugin.manifest.held()))
            .collect();
        self.sync_granted(wanted, &granted).await
    }

    /// [`Self::sync`], knowing what the user grants each installed plugin,
    /// switched on or not. One that goes or is replaced is told so first if it
    /// still has all that it runs with.
    pub async fn sync_granted(
        &self,
        wanted: Vec<(LoadedPlugin, HashMap<String, String>)>,
        granted: &Granted,
    ) -> DexResult<()> {
        let mut options = RuntimeOptions {
            storages: self.storages.clone(),
            budget: self.budget.clone(),
            directory: self.directory.clone(),
            history: self.history.clone(),
            ..RuntimeOptions::default()
        };
        if let Some(device) = &self.device {
            options.device = device.clone();
        }
        let runtime = PluginRuntime::with_options(options)?;
        let running = self.plugins.read().await.clone();
        let mut next = Vec::new();

        for (plugin, settings) in wanted {
            let name = plugin.manifest.name.clone();
            let capabilities = plugin.manifest.capabilities.to_vec();
            // Proxy mode has no native capabilities.
            let set: CapabilitySet = capabilities.iter().copied().collect();
            if let Err(e) = set.check_availability(false) {
                warn!(plugin = %name, "Plugin requires native layer, skipping: {}", e);
                continue;
            }

            let reads_gateway = reads_gateway(&plugin.manifest);
            let reads_messages = reads_messages(&plugin.manifest);
            let views_messages = views_messages(&plugin.manifest);
            let views_names = views_names(&plugin.manifest);
            let changes_presence = changes_presence(&plugin.manifest);
            let asks_directory = asks_directory(&plugin.manifest);
            let reads_rest = capabilities.contains(&Capability::Rest);
            let pictures = if views_names {
                self.pictures_of(&plugin)
            } else {
                Default::default()
            };
            let origin = Origin {
                pictures: pictures.clone(),
                code: plugin.code.clone(),
                modules: plugin.modules.clone(),
                settings: settings.clone(),
                capabilities,
                permissions: plugin.manifest.held(),
                told: plugin.manifest.told(),
            };
            let unchanged = running.iter().find(|slot| {
                slot.name == name
                    && [&slot.origin, &slot.rejected]
                        .iter()
                        .any(|seen| seen.as_deref() == Some(&origin))
            });
            if let Some(slot) = unchanged {
                next.push(slot.clone());
                continue;
            }
            // Before the one that replaces it starts, so that it finds what
            // this one saves now. One that is told is held until the new one is
            // in its place: traffic waits for that rather than pass both by.
            let replaced = running.iter().find(|slot| slot.name == name);
            let told = match replaced {
                Some(slot) => retire(slot, granted).await,
                None => None,
            };
            match runtime.instantiate_with_settings(&plugin, settings).await {
                Ok(instance) => {
                    debug!(plugin = %name, "Plugin instantiated for proxy interception");
                    let scene = instance.scene();
                    let instance = match (told, replaced) {
                        (Some(mut held), Some(slot)) => {
                            *held = instance;
                            slot.instance.clone()
                        }
                        _ => Arc::new(Mutex::new(instance)),
                    };
                    next.push(Slot {
                        scene,
                        instance,
                        reads_gateway,
                        reads_messages,
                        views_messages,
                        views_names,
                        pictures,
                        reads_rest,
                        changes_presence,
                        asks_directory,
                        name,
                        origin: Some(Arc::new(origin)),
                        rejected: None,
                    });
                }
                // A bad plugin shouldn't break the proxy, nor a bad update
                // stop the version that was running. That version must not
                // keep anything the user has since taken away: a plugin could
                // fail on purpose to hold on to it.
                Err(e) => {
                    error!(plugin = %name, "Failed to instantiate plugin: {}", e);
                    let kept = replaced.filter(|slot| {
                        (slot.origin.as_ref()).is_some_and(|old| old.within(&origin))
                    });
                    if let Some(slot) = kept {
                        if let Some(mut held) = told {
                            if let Err(e) = held.resume().await {
                                warn!(plugin = %name, "Failed to start the plugin over: {e}");
                            }
                        }
                        next.push(Slot {
                            rejected: Some(Arc::new(origin)),
                            ..slot.clone()
                        });
                    }
                }
            }
        }

        // Those that go without another in their place.
        for slot in &running {
            if !next.iter().any(|kept| kept.name == slot.name) {
                retire(slot, granted).await;
            }
        }

        self.want_directory(next.iter().any(|slot| slot.asks_directory));
        let past = hears_past_messages(&next).await;
        self.history.set_wanted(past);
        let renamed = !same_namers(&running, &next);
        *self.plugins.write().await = next;
        if renamed {
            self.names_changed();
        }
        self.presence_is_stale().await;
        Ok(())
    }

    /// The panels the running plugins want on screen.
    pub async fn scenes(&self) -> Vec<PluginScene> {
        let plugins = self.plugins.read().await;
        plugins
            .iter()
            .map(|slot| {
                let scene = slot.scene.get();
                PluginScene {
                    plugin: slot.name.clone(),
                    panels: scene.panels,
                    styles: scene.styles,
                    slots: scene.slots,
                    menu: scene.menu,
                }
            })
            .filter(|scene| {
                !scene.panels.is_empty()
                    || !scene.styles.is_empty()
                    || scene.slots.iter().any(|slot| !slot.items.is_empty())
                    || scene.menu.is_some()
            })
            .collect()
    }

    /// Tell a plugin that one of its buttons was pressed.
    pub async fn ui_event(&self, event: &UiEvent) {
        let instance = {
            let plugins = self.plugins.read().await;
            let slot = plugins.iter().find(|slot| slot.name == event.plugin);
            slot.map(|slot| slot.instance.clone())
        };
        let Some(instance) = instance else {
            return;
        };
        let json = serde_json::json!({ "panel": event.panel, "button": event.button });
        let mut plugin = instance.lock().await;
        if plugin.has_interface() {
            if let Err(e) = plugin.on_ui_event(&json.to_string()).await {
                warn!(plugin = %event.plugin, "UI event failed: {}", e);
            }
        }
    }

    /// Other plugins name people now, or the same ones anew.
    fn names_changed(&self) {
        self.names.forget_answers();
        self.renew_session.store(true, Ordering::SeqCst);
    }

    /// The running plugins that `may` see a kind of traffic.
    async fn instances(&self, may: fn(&Slot) -> bool) -> Vec<Arc<Mutex<PluginInstance>>> {
        let plugins = self.plugins.read().await;
        let allowed = plugins.iter().filter(|slot| may(slot));
        allowed.map(|slot| slot.instance.clone()).collect()
    }
}

/// Whether the same instances name people, each started from the same.
fn same_namers(before: &[Slot], after: &[Slot]) -> bool {
    let namers = |slots: &[Slot]| {
        let of = |slot: &Slot| slot.origin.as_ref().map(Arc::as_ptr);
        (slots.iter())
            .filter(|slot| slot.views_names)
            .map(|slot| (slot.name.clone(), of(slot)))
            .collect::<Vec<_>>()
    };
    namers(before) == namers(after)
}

/// Whether any of `slots` is to be told what messages said before.
async fn hears_past_messages(slots: &[Slot]) -> bool {
    for slot in slots.iter().filter(|slot| slot.reads_messages) {
        if slot.instance.lock().await.hears_past_messages() {
            return true;
        }
    }
    false
}

/// Whether a plugin is shown what goes over the Gateway. A script is told of
/// events only, so one that may hear none of the server's needs nothing
/// unpacked for it.
fn reads_gateway(manifest: &PluginManifest) -> bool {
    manifest.capabilities.contains(&Capability::Gateway) && {
        let held = manifest.held();
        permission::allows(&held, Permission::MessagesRead)
            || permission::allows(&held, Permission::ActivityRead)
            || permission::allows(&held, Permission::ViewMessages)
            || permission::allows(&held, Permission::ViewUsers)
    }
}

/// Whether a plugin is told of messages, and so what they were before.
fn reads_messages(manifest: &PluginManifest) -> bool {
    reads_gateway(manifest) && permission::allows(&manifest.held(), Permission::MessagesRead)
}

fn views_messages(manifest: &PluginManifest) -> bool {
    reads_gateway(manifest) && permission::allows(&manifest.held(), Permission::ViewMessages)
}

fn views_names(manifest: &PluginManifest) -> bool {
    reads_gateway(manifest) && permission::allows(&manifest.held(), Permission::ViewUsers)
}

fn changes_presence(manifest: &PluginManifest) -> bool {
    permission::allows(&manifest.held(), Permission::Presence)
}

/// What the user grants each installed plugin, by its name.
pub type Granted = HashMap<String, Vec<Permission>>;

/// Tell a plugin that is to go that it is being stopped, unless something it
/// runs with has been taken from it. One that was told is handed back, held.
async fn retire(slot: &Slot, granted: &Granted) -> Option<OwnedMutexGuard<PluginInstance>> {
    let still_its_own = (slot.origin.as_ref()).is_some_and(|origin| {
        granted.get(&slot.name).is_some_and(|granted| {
            (origin.permissions.iter()).all(|p| permission::allows(granted, *p))
        })
    });
    if !still_its_own {
        return None;
    }
    let mut plugin = slot.instance.clone().lock_owned().await;
    if !plugin.wants_stop() {
        return None;
    }
    if let Err(e) = plugin.stop().await {
        warn!(plugin = %slot.name, "Plugin failed as it was stopped: {e}");
    }
    Some(plugin)
}

impl Default for PluginProxyInterceptor {
    fn default() -> Self {
        Self::new()
    }
}
