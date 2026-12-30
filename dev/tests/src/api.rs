//! The API's table against what else states the API: the definition plugin
//! authors read, the engine's prelude and the guide.

use dexplugin::api::{event_named, request_named, EVENTS, REQUESTS};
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
        let permission = event_named(name).unwrap().permission.name();
        assert!(
            comment.contains(&format!("Permission: `{permission}`")),
            "{name} is declared without its permission: {comment}"
        );
        assert!(GUIDE.contains(name.as_str()), "the guide leaves out {name}");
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
fn the_definition_names_every_permission_of_the_table() {
    let listed = EVENTS
        .iter()
        .map(|event| event.permission)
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
