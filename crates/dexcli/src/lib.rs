//! Dexcord CLI library surface for testable command helpers.

mod ca;
mod consent;
mod device;
mod download;
mod injector;
pub mod launch;
mod plugin_check;
mod plugin_dev;
mod plugin_identity;
mod plugin_info;
mod plugin_install;
mod plugin_update;
mod plugins;
mod reload;
mod setup;
mod shortcut;
mod trust;
mod updates;

pub use ca::persist_ca;
pub use consent::{accept_plugin, ask_consent};
pub use device::{write_chosen, Desktop};
pub use download::{download_client, file_hash, Download, Source};
pub use injector::{inject_dll, is_dll_loaded, wait_for_process};
pub use injector::{tie_to_this_process, ChildGuard};
pub use launch::{
    crash_report_env, proxy_authority, proxy_command_args, proxy_server_arg,
    resolve_phoenix_executable, run_launch,
};
pub use plugin_check::{check_plugin, Checked};
pub use plugin_dev::{PluginDev, Synced};
pub use plugin_identity::set_aside_folder;
pub use plugin_info::{info_lines, matches_search};
pub use plugin_install::{install_lines, install_plugin, pack_plugin, uninstall_plugin};
pub use plugin_update::{
    prepare_rollback, prepare_update, replace_plugin, same_place, PendingUpdate,
};
pub use plugins::{
    configured_plugins, enabled_plugins, granted_permissions, new_plugin, open_plugin_loader,
    permission_lines, state_word,
};
pub use reload::{plugin_stamp, watch_plugins};
pub use setup::{remove_all, set_up, Footprint};
pub use shortcut::{add_shortcut, shortcut_in, show_error, start_menu};
pub use trust::{TrustStore, UserRootStore};
pub use updates::{
    check_updates, github_repository, log_updates, print_updates, UpdateStatus, GITHUB_API,
};
