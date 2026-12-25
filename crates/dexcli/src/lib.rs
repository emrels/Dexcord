//! Dexcord CLI library surface for testable command helpers.

mod ca;
mod injector;
pub mod launch;
mod plugins;

pub use ca::persist_ca;
pub use injector::{inject_dll, is_dll_loaded, wait_for_process};
pub use launch::{
    proxy_authority, proxy_command_args, proxy_server_arg, resolve_phoenix_executable, run_launch,
};
pub use plugins::{configured_plugins, enabled_plugins, open_plugin_loader};
