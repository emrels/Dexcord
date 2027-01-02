//! Config tests for Dexcord product crates.

use dexcore::DexConfig;
use tempfile::tempdir;

#[test]
fn config_default_values() {
    let config = DexConfig::default();
    assert!(config.proxy.enabled);
    assert_eq!(config.proxy.bind_addr, "127.0.0.1");
    assert_eq!(config.proxy.port, 8080);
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
fn a_switched_setting_keeps_the_rest_of_the_file() {
    let temp_dir = tempdir().unwrap();
    let path = temp_dir.path().join("made").join("config.toml");

    DexConfig::set_flag(&path, "privacy", "block_crash_reports", false).unwrap();
    let mut written = std::fs::read_to_string(&path).unwrap();
    written.push_str("\n[proxy]\nport = 9999\n");
    std::fs::write(&path, written).unwrap();
    DexConfig::set_flag(&path, "plugins", "check_updates", true).unwrap();

    let loaded = DexConfig::load_or_default(&path).unwrap();
    assert!(!loaded.privacy.block_crash_reports);
    assert!(loaded.plugins.check_updates);
    assert_eq!(loaded.proxy.port, 9999);
    assert_eq!(
        std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
        1
    );
}

#[test]
fn a_file_that_cannot_take_a_setting_is_left_as_it_is() {
    let temp_dir = tempdir().unwrap();
    let path = temp_dir.path().join("config.toml");
    for broken in ["privacy = 1\n", "[privacy\n"] {
        std::fs::write(&path, broken).unwrap();

        assert!(DexConfig::set_flag(&path, "privacy", "block_crash_reports", true).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
    }
}

#[test]
fn config_error_constructor_messages() {
    use dexcore::error::DexError;

    let err = DexError::proxy("connection refused");
    assert_eq!(err.to_string(), "Proxy error: connection refused");

    let err = DexError::plugin("invalid manifest");
    assert_eq!(err.to_string(), "Plugin error: invalid manifest");

    let err = DexError::signature_scan("pattern not found");
    assert_eq!(err.to_string(), "Signature scan failed: pattern not found");

    let err = DexError::gpui_ffi("function not found");
    assert_eq!(err.to_string(), "GPUI FFI error: function not found");

    let err = DexError::injection("dll not found");
    assert_eq!(err.to_string(), "Injection error: dll not found");

    let err = DexError::config("missing field");
    assert_eq!(err.to_string(), "Configuration error: missing field");

    let err = DexError::internal("unexpected state");
    assert_eq!(err.to_string(), "Internal error: unexpected state");

    let err = DexError::PluginNotFound {
        name: "my-plugin".to_string(),
    };
    assert_eq!(err.to_string(), "Plugin not found: my-plugin");

    let err = DexError::CapabilityDenied {
        capability: "gateway".to_string(),
        plugin: "my-plugin".to_string(),
    };
    assert_eq!(
        err.to_string(),
        "Plugin capability denied: gateway for plugin my-plugin"
    );
}
