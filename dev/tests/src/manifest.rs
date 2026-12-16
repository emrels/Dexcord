//! Manifest tests for Dexcord product crates.

use dexplugin::manifest::PluginManifest;
use tempfile::tempdir;

#[test]
fn plugin_manifest_is_compatible() {
    let temp_dir = tempdir().unwrap();
    let manifest_path = temp_dir.path().join("dexcord-plugin.toml");

    std::fs::write(
        &manifest_path,
        r#"
name = "test"
version = "0.1.0"
description = "Test"
capabilities = ["gateway"]
entry = "test::init"
min_api_version = "0.1.0"
"#,
    )
    .unwrap();

    let manifest = PluginManifest::load_from_dir(temp_dir.path()).unwrap();

    assert!(manifest.is_compatible("0.1.0"));
    assert!(manifest.is_compatible("0.2.0"));
    assert!(manifest.is_compatible("1.0.0"));
    assert!(!manifest.is_compatible("0.0.1"));
}

#[test]
fn plugin_manifest_validate_empty_name_error() {
    let temp_dir = tempdir().unwrap();
    let manifest_path = temp_dir.path().join("dexcord-plugin.toml");

    std::fs::write(
        &manifest_path,
        r#"
name = ""
version = "0.1.0"
description = "Test"
capabilities = ["gateway"]
entry = "test::init"
min_api_version = "0.1.0"
"#,
    )
    .unwrap();

    let manifest = PluginManifest::load_from_dir(temp_dir.path()).unwrap();
    let err = manifest.validate().unwrap_err();
    assert!(err.to_string().contains("Plugin name cannot be empty"));
}

#[test]
fn plugin_manifest_validate_empty_version_error() {
    let temp_dir = tempdir().unwrap();
    let manifest_path = temp_dir.path().join("dexcord-plugin.toml");

    std::fs::write(
        &manifest_path,
        r#"
name = "test"
version = ""
description = "Test"
capabilities = ["gateway"]
entry = "test::init"
min_api_version = "0.1.0"
"#,
    )
    .unwrap();

    let manifest = PluginManifest::load_from_dir(temp_dir.path()).unwrap();
    let err = manifest.validate().unwrap_err();
    assert!(err.to_string().contains("Plugin version cannot be empty"));
}

#[test]
fn plugin_manifest_validate_empty_entry_error() {
    let temp_dir = tempdir().unwrap();
    let manifest_path = temp_dir.path().join("dexcord-plugin.toml");

    std::fs::write(
        &manifest_path,
        r#"
name = "test"
version = "0.1.0"
description = "Test"
capabilities = ["gateway"]
entry = ""
min_api_version = "0.1.0"
"#,
    )
    .unwrap();

    let manifest = PluginManifest::load_from_dir(temp_dir.path()).unwrap();
    let err = manifest.validate().unwrap_err();
    assert!(err
        .to_string()
        .contains("Plugin entry point cannot be empty"));
}

#[test]
fn plugin_manifest_load_missing_file_error() {
    let temp_dir = tempdir().unwrap();
    let err = PluginManifest::load_from_dir(temp_dir.path()).unwrap_err();
    assert!(err.to_string().contains("Manifest not found"));
}

#[test]
fn builtin_plugin_manifests_parse_and_validate() {
    let workspace_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let plugins_dir = workspace_root.join("plugins");

    let logger = PluginManifest::load_from_dir(&plugins_dir.join("dexcord-logger")).unwrap();
    logger.validate().unwrap();
    assert_eq!(logger.name, "dexcord-logger");
    assert!(logger.settings_schema.is_some());

    let theme = PluginManifest::load_from_dir(&plugins_dir.join("dexcord-theme")).unwrap();
    theme.validate().unwrap();
    assert_eq!(theme.name, "dexcord-theme");
    let theme_schema = theme.settings_schema.as_ref().unwrap();
    assert!(theme_schema["properties"]["theme_name"]["default"] == "default");
    assert!(theme_schema["properties"]["custom_css"]["default"] == "");

    let ui_hider = PluginManifest::load_from_dir(&plugins_dir.join("dexcord-ui-hider")).unwrap();
    ui_hider.validate().unwrap();
    assert_eq!(ui_hider.name, "dexcord-ui-hider");
    let ui_schema = ui_hider.settings_schema.as_ref().unwrap();
    assert_eq!(
        ui_schema["properties"]["hidden_elements"]["type"],
        serde_json::json!("array")
    );
    assert_eq!(
        ui_schema["properties"]["hidden_elements"]["items"]["type"],
        serde_json::json!("string")
    );
}
