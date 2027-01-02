//! Dexcord core types, errors, logging, and configuration.

pub mod config;
pub mod error;
pub mod logging;
pub mod scene;

use std::path::PathBuf;

pub use config::*;
pub use error::*;
pub use logging::*;

/// Initialize the global tracing subscriber.
/// Call once at process startup (in dexproxy, dexhost, dexcli).
pub fn init_logging() -> Result<(), DexError> {
    logging::init()
}

/// Get the Dexcord data directory (%LOCALAPPDATA%\Dexcord)
pub fn data_dir() -> PathBuf {
    directories::ProjectDirs::from("com", "dexcord", "Dexcord")
        .map(|dirs| dirs.data_dir().to_path_buf())
        .unwrap_or_else(|| std::env::current_dir().unwrap().join("data"))
}

/// Names the configuration file to Discord, for the menu to change.
pub const CONFIG_PATH_VAR: &str = "DEXCORD_CONFIG";

/// Get the Dexcord config directory (%APPDATA%\Dexcord)
pub fn config_dir() -> PathBuf {
    directories::ProjectDirs::from("com", "dexcord", "Dexcord")
        .map(|dirs| dirs.config_dir().to_path_buf())
        .unwrap_or_else(|| std::env::current_dir().unwrap().join("config"))
}
