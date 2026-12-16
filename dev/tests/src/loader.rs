//! Loader tests for Dexcord product crates.

use dexplugin::loader::PluginLoader;
use tempfile::tempdir;

#[test]
fn plugin_loader_creation() {
    let temp_dir = tempdir().unwrap();
    let plugins_dir = temp_dir.path().join("plugins");
    let builtin_dir = temp_dir.path().join("builtin");

    let loader = PluginLoader::new(plugins_dir, builtin_dir, false).unwrap();

    assert!(loader.plugins().is_empty());
}

#[test]
fn plugin_loader_rejects_duplicate_names() {
    let temp_dir = tempdir().unwrap();
    let plugins_dir = temp_dir.path().join("plugins");
    let builtin_dir = temp_dir.path().join("builtin");

    let loader = PluginLoader::new(plugins_dir.clone(), builtin_dir, false).unwrap();

    let plugin1_dir = plugins_dir.join("test-plugin");
    let plugin2_dir = plugins_dir.join("test-plugin-dup");

    std::fs::create_dir_all(&plugin1_dir).unwrap();
    std::fs::create_dir_all(&plugin2_dir).unwrap();

    std::fs::write(
        plugin1_dir.join("dexcord-plugin.toml"),
        r#"
name = "duplicate"
version = "0.1.0"
description = "Test 1"
capabilities = ["gateway"]
entry = "test1::init"
"#,
    )
    .unwrap();
    std::fs::write(plugin1_dir.join("plugin.wasm"), b"").unwrap();

    std::fs::write(
        plugin2_dir.join("dexcord-plugin.toml"),
        r#"
name = "duplicate"
version = "0.1.0"
description = "Test 2"
capabilities = ["rest"]
entry = "test2::init"
"#,
    )
    .unwrap();
    std::fs::write(plugin2_dir.join("plugin.wasm"), b"").unwrap();

    // load_all() doesn't error on duplicates - it logs a warning and continues
    // Both duplicate plugins get rejected, resulting in 0 manifests loaded
    let manifests = loader.load_all().unwrap();
    assert_eq!(manifests.len(), 0);
}

#[test]
fn plugin_loader_missing_wasm_error() {
    let temp_dir = tempdir().unwrap();
    let plugins_dir = temp_dir.path().join("plugins");
    let builtin_dir = temp_dir.path().join("builtin");

    let loader = PluginLoader::new(plugins_dir.clone(), builtin_dir, false).unwrap();

    let plugin_dir = plugins_dir.join("no-wasm");
    std::fs::create_dir_all(&plugin_dir).unwrap();

    std::fs::write(
        plugin_dir.join("dexcord-plugin.toml"),
        r#"
name = "no-wasm"
version = "0.1.0"
description = "Test"
capabilities = ["gateway"]
entry = "test::init"
"#,
    )
    .unwrap();

    // load_all() doesn't error on missing WASM - it logs a warning and continues
    let manifests = loader.load_all().unwrap();
    assert_eq!(manifests.len(), 0);
}
