//! Tests for dexcore crate.

use dexcore::{config_dir, data_dir, DexConfig, DexError, DexResult};
use tempfile::tempdir;

#[test]
fn config_default_values() {
    let config = DexConfig::default();
    assert!(config.proxy.enabled);
    assert_eq!(config.proxy.bind_addr, "127.0.0.1");
    assert_eq!(config.proxy.port, 8080);
    assert_eq!(config.native.method, "side-load");
    assert_eq!(config.logging.level, "info");
}

#[test]
fn config_save_and_load_roundtrip() {
    let mut config = DexConfig::default();
    config.proxy.enabled = true;
    config.proxy.bind_addr = "127.0.0.1".to_string();
    config.proxy.port = 8080;

    let temp_dir = tempdir().unwrap();
    config
        .save(&temp_dir.path().join("test-config.toml"))
        .unwrap();

    let loaded = DexConfig::load_or_default(&temp_dir.path().join("test-config.toml")).unwrap();
    assert_eq!(loaded.proxy.enabled, true);
    assert_eq!(loaded.proxy.bind_addr, "127.0.0.1");
    assert_eq!(loaded.proxy.port, 8080);
}

#[test]
fn config_load_nonexistent_returns_default() {
    let temp_dir = tempdir().unwrap();
    let config_path = temp_dir.path().join("nonexistent.toml");

    let loaded = DexConfig::load_or_default(&config_path).unwrap();
    assert_eq!(loaded.proxy.port, 8080);
    assert_eq!(loaded.native.method, "side-load");
    assert_eq!(loaded.logging.level, "info");
}

#[test]
fn config_data_dir() {
    let data = data_dir();
    assert!(data.to_string_lossy().contains("Dexcord"));

    let config = config_dir();
    assert!(config.to_string_lossy().contains("Dexcord"));
}

#[test]
fn dex_result_type_alias_works() {
    fn returns_result() -> DexResult<i32> {
        Ok(42)
    }

    fn returns_error() -> DexResult<i32> {
        Err(DexError::config("test"))
    }

    assert_eq!(returns_result().unwrap(), 42);
    assert!(returns_error().is_err());
}
