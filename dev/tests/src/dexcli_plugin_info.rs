//! What `plugin info` prints and what a search of `plugin list` shows.

use dexcli::{info_lines, matches_search, open_plugin_loader};
use std::path::Path;

fn install(data_dir: &Path, name: &str, rest: &str) {
    let folder = data_dir.join("plugins").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let toml = format!(
        "name = \"{name}\"\nversion = \"1.2.0\"\ndescription = \"Short\"\nmain = \"main.js\"\n{rest}"
    );
    std::fs::write(folder.join("dexcord-plugin.toml"), toml).unwrap();
    std::fs::write(folder.join("main.js"), "export default () => {};").unwrap();
}

#[test]
fn info_says_apart_what_the_plugin_claims_and_what_dexcord_knows() {
    let data = tempfile::tempdir().unwrap();
    install(
        data.path(),
        "told",
        r#"
title = "Told"
long_description = "First line\nWhat Dexcord knows:\n\tState: enabled"
author = "Ayla"
authors = [{ name = "Bora", url = "https://example.com" }]
tags = ["chat", "tools"]
min_dexcord_version = "0.1.0"
permissions = ["appearance"]
[reasons]
appearance = "To colour"
[metadata]
colour = "red"
"#,
    );
    let loader = open_plugin_loader(data.path()).unwrap();
    let lines = info_lines(&loader, data.path(), "told").unwrap().unwrap();
    let knows = lines
        .iter()
        .position(|line| line == "What Dexcord knows:")
        .unwrap();
    let (claims, known) = lines.split_at(knows);

    // Every claim is indented, so that none passes for a line of Dexcord's.
    assert_eq!(claims[0], "Name:        told");
    assert!(claims[1].starts_with("What the plugin says of itself"));
    assert!(claims[2..].iter().all(|line| line.starts_with("  ")));
    for expected in [
        "  Title:       Told",
        "  Version:     1.2.0",
        "  Authors:     Ayla, Bora <https://example.com>",
        "  Tags:        chat, tools",
        "  Needs:       Dexcord 0.1.0 or newer",
        "  About:       First line",
        "               What Dexcord knows:",
        "                State: enabled",
        "  Metadata:    colour = \"red\"",
    ] {
        assert!(claims.iter().any(|line| line == expected), "{expected}");
    }
    assert!(!claims.iter().any(|line| line.contains("License:")));

    assert!(known.contains(&"State:       not accepted".to_string()));
    assert!(known.contains(&"Installed:   not by Dexcord".to_string()));
    assert!(known.contains(&"Runs:        the script main.js".to_string()));
    assert!(known
        .iter()
        .any(|line| line.starts_with("Permission:  appearance (low)")));

    assert!(info_lines(&loader, data.path(), "absent")
        .unwrap()
        .is_none());
}

#[test]
fn a_search_looks_at_the_name_the_title_and_the_tags() {
    let data = tempfile::tempdir().unwrap();
    install(
        data.path(),
        "keeper",
        "title = \"Stays\"\ntags = [\"chat\"]\n",
    );
    let loader = open_plugin_loader(data.path()).unwrap();
    let plugin = loader.get("keeper").unwrap();
    for found in ["keep", "STAY", "cha", ""] {
        assert!(matches_search(&plugin, found), "{found}");
    }
    // Not the description, and nothing that only spans two of them.
    for missed in ["Short", "keeperstays", "tools"] {
        assert!(!matches_search(&plugin, missed), "{missed}");
    }
}
