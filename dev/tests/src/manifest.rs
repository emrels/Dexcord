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

fn described(rest: &str) -> dexcore::DexResult<PluginManifest> {
    let dir = tempdir().unwrap();
    std::fs::write(
        dir.path().join("dexcord-plugin.toml"),
        format!("name = \"about\"\nversion = \"1.0.0\"\ndescription = \"Test\"\n{rest}"),
    )
    .unwrap();
    let manifest = PluginManifest::load_from_dir(dir.path())?;
    manifest.validate()?;
    Ok(manifest)
}

#[test]
fn a_manifest_describes_its_plugin() {
    let manifest = described(
        r#"
title = "About Me"
long_description = """
Two
lines."""
authors = [{ name = "Someone", url = "https://example.com" }, { name = "Else" }]
license = "GPL-3.0-only"
homepage = "https://example.com/about"
tags = ["chat", "look-2"]
changelog = "1.0.0\n- first"
min_dexcord_version = "0.1.0"

[metadata]
emoji = "wave"
limits = { most = 3 }
"#,
    )
    .unwrap();
    let about = &manifest.about;
    assert_eq!(about.title.as_deref(), Some("About Me"));
    assert_eq!(about.long_description.as_deref(), Some("Two\nlines."));
    assert_eq!(about.authors.len(), 2);
    assert_eq!(about.authors[1].url, None);
    assert_eq!(about.tags, ["chat", "look-2"]);
    assert_eq!(about.metadata["limits"]["most"], 3);
    assert!(manifest.is_compatible("0.1.0"));
    // Describing a plugin gives it nothing.
    assert!(manifest.capabilities.is_empty() && manifest.permissions.is_empty());
}

#[test]
fn a_plugin_for_a_newer_dexcord_is_incompatible() {
    let manifest = described("min_dexcord_version = \"99.0.0\"").unwrap();
    assert!(!manifest.is_compatible("0.1.0"));
}

#[test]
fn a_manifest_with_hostile_texts_is_refused() {
    let long = "a".repeat(9000);
    let many = ["\"a\""; 9].join(", ");
    let cases = [
        // An escape sequence and a turned reading direction.
        "title = \"\\u001b[2J\"".to_string(),
        "author = \"gnp\\u202e.exe\"".to_string(),
        "license = \"MIT\\nPermissions: none\"".to_string(),
        "changelog = \"\\u001b]0;x\\u0007\"".to_string(),
        "authors = [{ name = \"a\\rb\" }]".to_string(),
        "authors = [{ name = \"a\", mail = \"a@example.com\" }]".to_string(),
        format!("authors = [{}]", ["{ name = \"a\" }"; 9].join(", ")),
        "homepage = \"file:///c:/\"".to_string(),
        "repository = \"javascript:alert(1)\"".to_string(),
        "tags = [\"Chat\"]".to_string(),
        "tags = [\"\"]".to_string(),
        format!("tags = [{many}]"),
        format!("title = \"{long}\""),
        format!("long_description = \"{long}\""),
        "min_dexcord_version = \"new\"".to_string(),
        format!("[metadata]\nbig = \"{long}\""),
        "[metadata]\nwhen = 2026-12-30".to_string(),
        "[metadata]\nwhen = [{ at = 10:00:00 }]".to_string(),
        "title = \"a\\u200eb\"".to_string(),
        "author = \"a\\u2028b\"".to_string(),
        "long_description = \"seen\\rhidden\"".to_string(),
        format!("changelog = \"{}\"", "\\n".repeat(8001)),
        "entry = \"a\\u001b[2J::init\"".to_string(),
        "[settings_schema]\ntype = \"object\"\n[settings_schema.properties.a]\ntype = \"string\"\ntitle = \"a\\nb\"".to_string(),
        "[default_settings]\na = \"\\u001b[2J\"".to_string(),
    ];
    for case in cases {
        let shown: String = case.chars().take(80).collect();
        assert!(described(&case).is_err(), "{shown}");
    }
}

#[test]
fn a_refused_name_is_not_printed_as_it_is() {
    let dir = tempdir().unwrap();
    std::fs::write(
        dir.path().join("dexcord-plugin.toml"),
        "name = \"\\u001b[2J\"\nversion = \"1.0.0\"\ndescription = \"Test\"\n",
    )
    .unwrap();
    let manifest = PluginManifest::load_from_dir(dir.path()).unwrap();
    let why = manifest.validate().unwrap_err().to_string();
    assert!(!why.contains('\u{1b}'), "{why:?}");
}

#[test]
fn an_unreadable_manifest_is_not_quoted_as_it_is() {
    // A raw escape in the file, and an unknown field named with one.
    let cases = [
        "title = \"\u{1b}[2J\"",
        "authors = [{ name = \"a\", \"\\u001b[2J\" = 1 }]",
        "version = \"\\u001b[2J\"",
    ];
    for case in cases {
        let why = described(case).unwrap_err().to_string();
        assert!(!why.contains('\u{1b}'), "{why:?}");
    }
}

#[test]
fn long_texts_may_use_windows_line_endings() {
    let manifest = described("long_description = \"a\\r\\nb\"").unwrap();
    assert_eq!(manifest.about.long_description.as_deref(), Some("a\r\nb"));
}

#[test]
fn a_script_plugin_is_told_every_field_of_its_manifest() {
    let temp_dir = tempdir().unwrap();
    std::fs::write(
        temp_dir.path().join("dexcord-plugin.toml"),
        r##"
name = "told"
version = "1.2.0"
description = "Short"
main = "main.js"
title = "Told"
long_description = "Longer"
author = "Ayla"
authors = [{ name = "Bora" }]
license = "GPL-3.0-only"
homepage = "https://example.com"
repository = "https://github.com/example/told"
tags = ["chat"]
changelog = "First"
min_dexcord_version = "0.1.0"
permissions = ["appearance"]

[metadata]
colour = "#ff0000"
"##,
    )
    .unwrap();

    let told = PluginManifest::load_from_dir(temp_dir.path())
        .unwrap()
        .told();

    // Nothing else: what is not listed here, a script cannot read.
    assert_eq!(
        told,
        serde_json::json!({
            "name": "told",
            "version": "1.2.0",
            "description": "Short",
            "title": "Told",
            "longDescription": "Longer",
            "authors": [{ "name": "Ayla" }, { "name": "Bora" }],
            "license": "GPL-3.0-only",
            "homepage": "https://example.com",
            "repository": "https://github.com/example/told",
            "tags": ["chat"],
            "changelog": "First",
            "metadata": { "colour": "#ff0000" },
            "permissions": ["appearance"],
        })
    );
}
