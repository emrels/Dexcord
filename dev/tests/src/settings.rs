//! Settings tests for Dexcord product crates.

use dexplugin::settings::PluginSettings;
use tempfile::tempdir;

#[test]
fn plugin_settings_basic_operations() {
    let temp_dir = tempdir().unwrap();
    let mut settings = PluginSettings::with_dir(temp_dir.path().to_path_buf());

    let value = serde_json::json!({"key": "value", "number": 42});
    settings.set("test-plugin", value.clone()).unwrap();
    assert_eq!(settings.get("test-plugin"), Some(value));

    let new_value = serde_json::json!({"new": "data"});
    settings.set("test-plugin", new_value.clone()).unwrap();
    assert_eq!(settings.get("test-plugin"), Some(new_value));
}

#[test]
fn plugin_settings_migrate() {
    let temp_dir = tempdir().unwrap();
    let mut settings = PluginSettings::with_dir(temp_dir.path().to_path_buf());

    settings
        .set("migrate-test", serde_json::json!({"old_field": "value"}))
        .unwrap();

    settings
        .migrate("migrate-test", |v| {
            let mut obj = v.as_object().unwrap().clone();
            obj.insert("new_field".to_string(), serde_json::json!("migrated"));
            serde_json::Value::Object(obj)
        })
        .unwrap();

    let migrated = settings.get("migrate-test").unwrap();
    assert_eq!(migrated.get("old_field"), Some(&serde_json::json!("value")));
    assert_eq!(
        migrated.get("new_field"),
        Some(&serde_json::json!("migrated"))
    );
}

#[test]
fn plugin_settings_migrate_missing_returns_error() {
    let temp_dir = tempdir().unwrap();
    let mut settings = PluginSettings::with_dir(temp_dir.path().to_path_buf());

    let err = settings
        .migrate("nonexistent", |_| serde_json::json!({}))
        .unwrap_err();
    assert!(err.to_string().contains("Plugin not found: nonexistent"));
}

#[test]
fn plugin_settings_load_roundtrip() {
    let temp_dir = tempdir().unwrap();
    let manifest_dir = temp_dir.path().join("plugin");
    std::fs::create_dir_all(&manifest_dir).unwrap();
    std::fs::write(
        manifest_dir.join("dexcord-plugin.toml"),
        r#"
name = "roundtrip-plugin"
version = "0.1.0"
description = "Roundtrip test"
capabilities = ["gateway"]
entry = "roundtrip::init"
min_api_version = "0.1.0"

[default_settings]
enabled = true
"#,
    )
    .unwrap();

    let manifest = dexplugin::manifest::PluginManifest::load_from_dir(&manifest_dir).unwrap();
    let settings_dir = temp_dir.path().join("settings");

    let mut first = PluginSettings::with_dir(settings_dir.clone());
    first.load(&manifest).unwrap();
    assert_eq!(
        first.get("roundtrip-plugin"),
        Some(serde_json::json!({"enabled": true}))
    );

    first
        .set("roundtrip-plugin", serde_json::json!({"enabled": false}))
        .unwrap();

    let mut second = PluginSettings::with_dir(settings_dir);
    second.load(&manifest).unwrap();
    assert_eq!(
        second.get("roundtrip-plugin"),
        Some(serde_json::json!({"enabled": false}))
    );
}
