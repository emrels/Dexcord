//! The API's table against what else states the API: the definition plugin
//! authors read, the engine's prelude and the guide.

use dexplugin::api::{event_named, refusal, request_named, EVENTS, REQUESTS, SCRIPT_API};
use dexplugin::manifest::API_DEFINITION;
use std::collections::BTreeSet;

const PRELUDE: &str = include_str!("../../../crates/dexjs/src/prelude.js");
const GUIDE: &str = include_str!("../../../docs/plugin-api.md");

/// The members of `interface Events`, each with the comment above it.
fn declared_events() -> Vec<(String, String)> {
    let body = API_DEFINITION
        .lines()
        .skip_while(|line| *line != "export interface Events {")
        .skip(1)
        .take_while(|line| *line != "}");
    let mut events = Vec::new();
    let mut comment = String::new();
    for line in body {
        let line = line.trim();
        if line.starts_with("/**") || line.starts_with('*') {
            comment.push_str(line);
            comment.push(' ');
        } else if let Some((name, _)) = line.split_once(':') {
            events.push((name.to_string(), std::mem::take(&mut comment)));
        }
    }
    events
}

#[test]
fn the_definition_declares_the_events_of_the_table() {
    let declared = declared_events();
    let names: Vec<_> = declared.iter().map(|(name, _)| name.as_str()).collect();
    let listed: Vec<_> = EVENTS.iter().map(|event| event.name).collect();
    assert_eq!(names, listed);
    for (name, comment) in &declared {
        match event_named(name).unwrap().permission {
            Some(permission) => assert!(
                comment.contains(&format!("Permission: `{}`", permission.name())),
                "{name} is declared without its permission: {comment}"
            ),
            None => assert!(!comment.contains("Permission:"), "{name}: {comment}"),
        }
    }
}

#[test]
fn the_prelude_asks_only_for_listed_requests() {
    // `storage.set` is written out by hand, the rest goes through `ask`.
    let asked: BTreeSet<&str> = PRELUDE
        .split(r#"ask(""#)
        .skip(1)
        .chain(PRELUDE.split(r#""name":""#).skip(1))
        .filter_map(|rest| rest.split('"').next())
        .collect();
    let listed: BTreeSet<&str> = REQUESTS.iter().map(|request| request.name).collect();
    assert_eq!(asked, listed);
    assert!(request_named("fetch").is_none());
}

#[test]
fn the_prelude_names_only_listed_events() {
    // What the engine is called with besides the events `dx.on` takes.
    let own = ["press", "menuClosed", "timer"];
    let named = PRELUDE.split(r#"event === ""#).skip(1);
    for name in named.filter_map(|rest| rest.split('"').next()) {
        assert!(own.contains(&name) || event_named(name).is_some(), "{name}");
    }
}

/// Each request but `subscribe`, with the member that makes it: where the
/// definition declares it and how the guide's table writes it.
const MEMBERS: &[(&str, &str, &str, &str)] = &[
    ("users.get", "Users", "get(", "`dx.users.get("),
    ("users.me", "Users", "me(", "`dx.users.me("),
    ("guilds.get", "Guilds", "get(", "`dx.guilds.get("),
    ("channels.get", "Channels", "get(", "`dx.channels.get("),
    ("members.get", "Members", "get(", "`dx.members.get("),
    ("voice.get", "Voice", "get(", "`dx.voice.get("),
    ("style.add", "Dexcord", "style(", "`dx.style("),
    ("style.remove", "Dexcord", "style(", "`dx.style("),
    ("ui.slot", "Interface", "slot(", "`dx.ui.slot("),
    ("ui.remove", "Interface", "slot(", "`dx.ui.slot("),
    ("ui.menu", "Interface", "menu(", "`dx.ui.menu("),
    ("ui.menu.close", "Interface", "menu(", "`dx.ui.menu("),
    ("device.copy", "Device", "copy(", "`dx.device.copy("),
    ("device.open", "Device", "openLink(", "`dx.device.openLink("),
    ("device.save", "Device", "saveFile(", "`dx.device.saveFile("),
    ("block.add", "Dexcord", "block(", "`dx.block("),
    ("block.remove", "Dexcord", "block(", "`dx.block("),
    (
        "presence.refresh",
        "PresenceControl",
        "refresh(",
        "`dx.presence.refresh(",
    ),
    ("timer.set", "Dexcord", "setTimeout(", "`dx.setTimeout("),
    ("timer.clear", "Dexcord", "setInterval(", "`dx.setInterval("),
    (
        "permissions.has",
        "Permissions",
        "has(",
        "`dx.permissions.has(",
    ),
    ("settings.get", "Settings", "get<", "`dx.settings.get("),
    ("plugin.info", "Dexcord", "plugin:", "`dx.plugin`"),
    ("storage.get", "Storage", "get<", "`dx.storage.get`"),
    ("storage.set", "Storage", "set(", "`dx.storage.get` / `set`"),
    ("storage.delete", "Storage", "delete(", "/ `delete`"),
    ("log", "Log", "info(", "`dx.log.info`"),
];

/// The comment above `member` of `interface` in the definition.
fn comment_of(interface: &str, member: &str) -> String {
    let opening = format!("export interface {interface} ");
    let mut lines = API_DEFINITION
        .lines()
        .skip_while(|line| !line.starts_with(&opening));
    assert!(lines.next().is_some(), "there is no interface {interface}");
    let mut comment = String::new();
    for line in lines.take_while(|line| *line != "}") {
        let line = line.trim();
        if line.starts_with("/**") || line.starts_with('*') {
            comment.push_str(line);
            comment.push(' ');
        } else if line.starts_with(member) || line.starts_with(&format!("readonly {member}")) {
            return comment;
        } else {
            comment.clear();
        }
    }
    panic!("{interface} has no member {member}");
}

/// The permission column of the guide's row for `written`.
fn guide_permission(written: &str) -> &'static str {
    let row = GUIDE
        .lines()
        .find(|line| line.starts_with('|') && line.contains(written))
        .unwrap_or_else(|| panic!("the guide's table has no row for {written}"));
    // A `\|` inside a cell does not end it.
    let row = row.replace("\\|", " ");
    row.split('|').nth(2).unwrap().trim().to_string().leak()
}

#[test]
fn each_member_states_the_permission_the_table_asks_for() {
    let named: BTreeSet<&str> = MEMBERS.iter().map(|member| member.0).collect();
    let listed: BTreeSet<&str> = REQUESTS
        .iter()
        .map(|request| request.name)
        .filter(|name| *name != "subscribe")
        .collect();
    assert_eq!(named, listed);

    for (name, interface, member, written) in MEMBERS {
        let comment = comment_of(interface, member);
        match request_named(name).unwrap().permission {
            Some(permission) => {
                let permission = permission.name();
                assert!(
                    comment.contains(&format!("Permission: `{permission}`")),
                    "{interface}.{member} is declared without {permission}: {comment}"
                );
                assert_eq!(
                    guide_permission(written),
                    format!("`{permission}`"),
                    "{name}"
                );
            }
            None => {
                assert!(!comment.contains("Permission:"), "{name}: {comment}");
                assert_eq!(guide_permission(written), "none", "{name}");
            }
        }
    }
    for event in EVENTS {
        let written = match event.name {
            "messageSend" => "`dx.on(\"messageSend\"",
            "presenceSend" => "`dx.on(\"presenceSend\"",
            "stop" => "`dx.on(\"stop\"",
            name => name,
        };
        let permission = event
            .permission
            .map_or_else(|| "none".to_string(), |p| format!("`{}`", p.name()));
        assert_eq!(guide_permission(written), permission, "{}", event.name);
    }
}

#[test]
fn the_definition_names_every_permission_of_the_table() {
    let listed = EVENTS
        .iter()
        .filter_map(|event| event.permission)
        .chain(REQUESTS.iter().filter_map(|request| request.permission));
    for permission in listed {
        let row = format!("// | `{}`", permission.name());
        assert!(
            API_DEFINITION.lines().any(|line| line.starts_with(&row)),
            "the definition's table leaves out {}",
            permission.name()
        );
        assert!(permission.capability().is_some());
    }
}

#[test]
fn a_plugin_for_another_api_version_is_refused_with_the_reason() {
    let first = format!("// Dexcord plugin API, version {SCRIPT_API}.");
    assert_eq!(API_DEFINITION.lines().next(), Some(first.as_str()));
    assert_eq!(refusal(None), None);
    assert_eq!(refusal(Some(SCRIPT_API)), None);
    assert!(refusal(Some(SCRIPT_API + 1))
        .unwrap()
        .contains("update Dexcord"));
    assert!(refusal(Some(1)).unwrap().contains("plugin needs an update"));

    let dir = tempfile::tempdir().unwrap();
    let validated = |rest: &str| {
        std::fs::write(
            dir.path().join("dexcord-plugin.toml"),
            format!("name = \"v\"\nversion = \"1.0.0\"\ndescription = \"d\"\n{rest}"),
        )
        .unwrap();
        dexplugin::manifest::PluginManifest::load_from_dir(dir.path())?.validate()
    };
    assert!(validated("main = \"main.js\"\napi = 2\n").is_ok());
    let newer = validated("main = \"main.js\"\napi = 3\n").unwrap_err();
    assert!(newer.to_string().contains("script API 3"), "{newer}");
    assert!(validated("api = 2\n").is_err());

    // The reason is the version, not what this one cannot read of the rest.
    for rest in [
        "permissions = [\"teleport\"]\n",
        "permissions = [\"network\"]\n",
        "[settings.a]\ntype = \"color\"\ndefault = \"\"\n",
    ] {
        let why = validated(&format!("main = \"main.js\"\napi = 3\n{rest}")).unwrap_err();
        assert!(why.to_string().contains("update Dexcord"), "{why}");
    }
}
