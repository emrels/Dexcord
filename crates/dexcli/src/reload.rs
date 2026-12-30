//! Applies plugin changes to a running proxy.

use crate::plugins::{configured_plugins, granted_permissions, open_plugin_loader};
use dexplugin::storage::is_storage_file;
use dexproxy::PluginProxyInterceptor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const INTERVAL: Duration = Duration::from_secs(2);

/// The files a plugin's behaviour comes from, with their times and sizes.
pub type Stamp = Vec<(PathBuf, Option<SystemTime>, u64)>;

/// What is installed under `data_dir`, switched on and set, right now.
pub fn plugin_stamp(data_dir: &Path) -> Stamp {
    let mut stamp = Stamp::new();
    visit(&data_dir.join("plugins"), 2, &mut stamp);
    visit(&data_dir.join("builtin-plugins"), 2, &mut stamp);
    // A plugin writing its storage is not a change to it.
    stamp.retain(|(path, ..)| !path.file_name().is_some_and(is_storage_file));
    visit(&data_dir.join("plugin-settings"), 1, &mut stamp);
    stamp.sort();
    stamp
}

fn visit(dir: &Path, depth: u8, stamp: &mut Stamp) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            if depth > 1 {
                visit(&entry.path(), depth - 1, stamp);
            }
        } else {
            stamp.push((entry.path(), metadata.modified().ok(), metadata.len()));
        }
    }
}

/// Keep `interceptor` in step with the plugins under `data_dir`: switched on
/// or off, reconfigured, installed or removed. Runs until dropped.
///
/// `applied` is the stamp taken before the running plugins were loaded. A
/// change is applied once the files have stayed the same for one interval, so
/// that a copy in progress is not read.
pub async fn watch_plugins(
    data_dir: PathBuf,
    mut applied: Stamp,
    interceptor: Arc<PluginProxyInterceptor>,
) {
    let mut last = applied.clone();
    loop {
        tokio::time::sleep(INTERVAL).await;
        let now = plugin_stamp(&data_dir);
        let settled = now == last;
        last = now;
        if !settled || last == applied {
            continue;
        }
        applied = last.clone();
        let result = match open_plugin_loader(&data_dir) {
            Ok(loader) => {
                let granted = granted_permissions(&loader);
                interceptor
                    .sync_granted(configured_plugins(&loader), &granted)
                    .await
            }
            Err(e) => Err(e),
        };
        match result {
            Ok(()) => tracing::info!("Plugin changes applied"),
            Err(e) => tracing::warn!("Keeping the running plugins: {e}"),
        }
    }
}
