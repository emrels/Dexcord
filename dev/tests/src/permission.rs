//! The table of permissions.

use dexplugin::capability::RiskLevel;
use dexplugin::permission::{allows, sees_messages, warnings, Permission, PERMISSIONS};
use std::collections::HashSet;

fn all() -> [Permission; 8] {
    use Permission::*;
    let all = [
        Appearance,
        Interface,
        Messages,
        MessagesRead,
        MessagesKeep,
        Outgoing,
        Storage,
        Network,
    ];
    // Adding a permission must add it here too.
    for permission in all {
        match permission {
            Appearance | Interface | Messages | MessagesRead | MessagesKeep => {}
            Outgoing | Storage | Network => {}
        }
    }
    all
}

#[test]
fn every_permission_has_one_row_and_its_written_name() {
    assert_eq!(PERMISSIONS.len(), all().len());
    let listed: HashSet<&str> = PERMISSIONS.iter().map(|entry| entry.name).collect();
    assert_eq!(listed.len(), all().len());
    for permission in all() {
        let name = permission.name();
        assert_eq!(serde_json::to_value(permission).unwrap(), name);
        assert!(!permission.tells().is_empty(), "{name}");
    }
}

#[test]
fn the_riskiest_come_first() {
    let order = |risk| match risk {
        RiskLevel::Low => 0,
        RiskLevel::Medium => 1,
        RiskLevel::High => 2,
        RiskLevel::Critical => 3,
    };
    let risks: Vec<_> = PERMISSIONS.iter().map(|entry| order(entry.risk)).collect();
    assert!(risks.windows(2).all(|pair| pair[0] >= pair[1]), "{risks:?}");
    assert_eq!(Permission::Outgoing.risk(), RiskLevel::Critical);
}

#[test]
fn an_area_holds_its_actions_and_an_action_only_itself() {
    use Permission::*;
    let area = [Messages];
    assert!(allows(&area, MessagesRead) && allows(&area, MessagesKeep));
    assert!(!allows(&[MessagesRead], MessagesKeep));
    assert!(!allows(&[MessagesKeep], MessagesRead));
    assert!(!allows(&[MessagesRead], Messages));
    assert!(sees_messages(&[Outgoing]));
    assert!(!sees_messages(&[MessagesKeep]));
}

#[test]
fn combinations_are_warned_of() {
    use Permission::*;
    assert_eq!(warnings(&[MessagesRead]), [""; 0]);
    assert_eq!(warnings(&[MessagesKeep, Storage]), [""; 0]);
    assert!(warnings(&[MessagesRead, Storage])[0].contains("copies"));
    assert!(warnings(&[Appearance, Interface])[0].contains("imitate"));
    assert_eq!(
        warnings(&[Messages, Storage, Appearance, Interface]).len(),
        2
    );
}

#[test]
fn keeping_cannot_be_asked_for_without_reading() {
    let dir = tempfile::tempdir().unwrap();
    let load = |permissions: &str| {
        std::fs::write(
            dir.path().join("dexcord-plugin.toml"),
            format!(
                "name = \"k\"\nversion = \"1.0.0\"\ndescription = \"d\"\n\
                 main = \"main.js\"\npermissions = [{permissions}]\n"
            ),
        )
        .unwrap();
        dexplugin::manifest::PluginManifest::load_from_dir(dir.path())
    };
    assert!(load(r#""messages.keep""#).is_err());
    for enough in [r#""messages""#, r#""messages.keep", "messages.read""#] {
        assert!(load(enough).is_ok(), "{enough}");
    }
}
