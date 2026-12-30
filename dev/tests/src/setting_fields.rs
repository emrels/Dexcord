//! Plugin settings: what a plugin reads, what can be edited, and persistence.

use dexcli::{configured_plugins, open_plugin_loader};
use dexplugin::fields::{effective_values, runtime_values, setting_fields, FieldKind};
use dexplugin::manifest::PluginManifest;
use serde_json::{json, Value};
use std::path::Path;
use tempfile::tempdir;

const MANIFEST: &str = r#"
name = "demo"
version = "0.1.0"
description = "Test"
capabilities = ["gateway"]

[settings_schema]
type = "object"
additionalProperties = false

[settings_schema.properties.enabled]
type = "boolean"
title = "Do the thing"
default = true

[settings_schema.properties.limit]
type = "integer"
minimum = 1
maximum = 3
default = 2

[settings_schema.properties.mode]
type = "string"
enum = ["all", "some"]
default = "all"

[settings_schema.properties.note]
type = "string"
default = "hello"
"#;

fn install(data: &Path) {
    let dir = data.join("plugins").join("demo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("dexcord-plugin.toml"), MANIFEST).unwrap();
    std::fs::write(dir.join("plugin.wasm"), b"").unwrap();
}

fn manifest(data: &Path) -> PluginManifest {
    PluginManifest::load_from_dir(&data.join("plugins").join("demo")).unwrap()
}

fn stored(data: &Path) -> Value {
    let path = data.join("plugin-settings").join("demo.json");
    let text = std::fs::read_to_string(path).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["values"].clone()
}

#[test]
fn schema_defaults_are_overridden_by_stored_values() {
    let data = tempdir().unwrap();
    install(data.path());

    let values = effective_values(&manifest(data.path()), Some(json!({ "mode": "some" })));

    assert_eq!(values["enabled"], true);
    assert_eq!(values["mode"], "some");
    let read = runtime_values(&values);
    assert_eq!(read["enabled"], "true");
    assert_eq!(read["limit"], "2");
    assert_eq!(read["mode"], "some");
}

#[test]
fn every_property_becomes_a_control() {
    let data = tempdir().unwrap();
    install(data.path());
    let manifest = manifest(data.path());

    let fields = setting_fields(&manifest, &effective_values(&manifest, None));

    let kinds: Vec<_> = fields.iter().map(|f| (f.key.as_str(), &f.kind)).collect();
    assert_eq!(fields[0].label, "Do the thing");
    assert_eq!(fields[1].label, "limit");
    assert_eq!(kinds[0], ("enabled", &FieldKind::Toggle(true)));
    let number = FieldKind::Number {
        value: 2,
        min: 1,
        max: 3,
    };
    assert_eq!(kinds[1], ("limit", &number));
    let choice = FieldKind::Choice {
        options: vec![json!("all"), json!("some")],
        selected: 0,
    };
    assert_eq!(kinds[2], ("mode", &choice));
    assert_eq!(kinds[3], ("note", &FieldKind::Fixed("hello".into())));
}

#[test]
fn a_changed_setting_reaches_the_plugin() {
    let data = tempdir().unwrap();
    install(data.path());
    crate::dexcli_plugins::accept(data.path(), "demo");

    open_plugin_loader(data.path())
        .unwrap()
        .set_setting("demo", "enabled", json!(false))
        .unwrap();
    let loader = open_plugin_loader(data.path()).unwrap();

    let configured = configured_plugins(&loader);
    assert_eq!(configured[0].1["enabled"], "false");
    assert_eq!(configured[0].1["mode"], "all");
    assert_eq!(stored(data.path())["enabled"], false);
}

#[test]
fn a_value_outside_the_schema_is_refused() {
    let data = tempdir().unwrap();
    install(data.path());
    let loader = open_plugin_loader(data.path()).unwrap();

    assert!(loader.set_setting("demo", "limit", json!(9)).is_err());
    assert!(loader.set_setting("demo", "unknown", json!(1)).is_err());
    assert!(loader.set_setting("absent", "limit", json!(1)).is_err());
    assert_eq!(loader.runtime_settings("demo")["limit"], "2");
}

#[test]
fn hand_edits_made_while_loaded_are_kept() {
    let data = tempdir().unwrap();
    install(data.path());
    let loader = open_plugin_loader(data.path()).unwrap();
    loader.set_setting("demo", "limit", json!(3)).unwrap();
    let path = data.path().join("plugin-settings").join("demo.json");
    let edited = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\"limit\": 3", "\"limit\": 1");
    std::fs::write(&path, edited).unwrap();

    loader.set_setting("demo", "mode", json!("some")).unwrap();

    assert_eq!(stored(data.path())["limit"], 1);
    assert_eq!(stored(data.path())["mode"], "some");
}

#[test]
fn an_unreadable_settings_file_is_backed_up_before_it_is_replaced() {
    let data = tempdir().unwrap();
    install(data.path());
    let loader = open_plugin_loader(data.path()).unwrap();
    let path = data.path().join("plugin-settings").join("demo.json");
    std::fs::write(&path, "{ a hand edit gone wrong").unwrap();

    loader.set_setting("demo", "limit", json!(1)).unwrap();

    let backup = std::fs::read_to_string(path.with_extension("json.bak")).unwrap();
    assert_eq!(backup, "{ a hand edit gone wrong");
    assert_eq!(stored(data.path())["limit"], 1);
}

#[test]
fn untouched_properties_are_not_written_down() {
    let data = tempdir().unwrap();
    install(data.path());

    let loader = open_plugin_loader(data.path()).unwrap();
    loader.set_setting("demo", "limit", json!(3)).unwrap();

    assert_eq!(stored(data.path()), json!({ "limit": 3 }));
}
