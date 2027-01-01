//! The directory of servers and people, kept while a plugin may ask about it.

use super::PluginProxyInterceptor;
use dexplugin::capability::Permission;
use dexplugin::directory::SharedDirectory;
use dexplugin::manifest::PluginManifest;
use dexplugin::permission;
use std::sync::atomic::Ordering;

impl PluginProxyInterceptor {
    /// What plugins are answered from: a runtime that is to make instances for
    /// [`Self::add_plugin`] takes this one.
    pub fn directory(&self) -> SharedDirectory {
        self.directory.clone()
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
