//! Data dir tests for Dexcord product crates.

use dexcore::{config_dir, data_dir};
use std::path::PathBuf;

#[test]
fn data_dir_returns_dexcord_path() {
    let data = data_dir();
    assert!(data.to_string_lossy().contains("Dexcord"));

    let config = config_dir();
    assert!(config.to_string_lossy().contains("Dexcord"));
}

#[test]
fn data_dir_is_absolute() {
    let data = data_dir();
    assert!(data.is_absolute());

    let config = config_dir();
    assert!(config.is_absolute());
}

#[test]
fn data_dir_and_config_dir_differ() {
    let data = data_dir();
    let config = config_dir();
    // On Windows, these should be different (LOCALAPPDATA vs APPDATA)
    assert_ne!(data, config);
}
