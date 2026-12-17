//! Dexcord CLI library surface for testable command helpers.

mod injector;
pub mod launch;

pub use injector::{inject_dll, is_dll_loaded, wait_for_process};
pub use launch::{
    proxy_authority, proxy_command_args, proxy_server_arg, resolve_phoenix_executable, run_launch,
};
