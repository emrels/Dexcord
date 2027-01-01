//! The directory of servers and people, kept while a plugin may ask about it.

use super::PluginProxyInterceptor;
use dexplugin::capability::Permission;
use dexplugin::directory::SharedDirectory;
use dexplugin::manifest::PluginManifest;
use dexplugin::permission;
use dexplugin::runtime::GATEWAY_MESSAGE_EXPORT;
use std::sync::atomic::Ordering;
use tracing::{info, warn};

impl PluginProxyInterceptor {
    /// What plugins are answered from: a runtime that is to make instances for
    /// [`Self::add_plugin`] takes this one.
    pub fn directory(&self) -> SharedDirectory {
        self.directory.clone()
    }

    /// Take a message of the server into the directory, if a plugin may ask.
    pub(super) fn take_in(&self, text: &str) {
        if !self.directory_wanted.load(Ordering::SeqCst) {
            return;
        }
        let signed_in = self.directory.apply(text);
        // The last plugin that may ask can have gone meanwhile.
        if !self.directory_wanted.load(Ordering::SeqCst) {
            self.directory.clear();
        } else if signed_in {
            let counts = self.directory.counts();
            info!(
                guilds = counts.guilds,
                channels = counts.channels,
                users = counts.users,
                members = counts.members,
                "Directory filled by a sign-in"
            );
        }
    }

    /// Tell scripts of what the server says happened, which none can answer.
    /// Compiled plugins are shown message events only.
    pub(super) async fn tell_notice(&self, text: &str) {
        for instance in self
            .instances(|slot| slot.reads_gateway || slot.asks_directory)
            .await
        {
            let mut plugin = instance.lock().await;
            if !plugin.is_script() || !plugin.has_export(GATEWAY_MESSAGE_EXPORT) {
                continue;
            }
            if let Err(e) = plugin.kept_of("s2c", text).await {
                warn!(plugin = %plugin.manifest_name(), "Plugin failed on an event: {e}");
            }
        }
    }

    /// Keep the directory only while a plugin may ask about it.
    pub(super) fn want_directory(&self, wanted: bool) {
        self.directory_wanted.store(wanted, Ordering::SeqCst);
        if !wanted {
            self.directory_asked.store(false, Ordering::SeqCst);
            self.directory.clear();
        }
    }
}

pub(super) fn asks_directory(manifest: &PluginManifest) -> bool {
    manifest.main.is_some() && permission::allows(&manifest.held(), Permission::Directory)
}
