//! Dexcord CLI library surface for testable command helpers.

mod launch;

pub use launch::{
    proxy_authority, proxy_command_args, proxy_server_arg, resolve_phoenix_executable, run_launch,
};
