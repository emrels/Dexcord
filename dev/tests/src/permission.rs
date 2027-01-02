//! The table of permissions.

use dexplugin::capability::RiskLevel;
use dexplugin::permission::{allows, sees_messages, warnings, Permission, PERMISSIONS};
use std::collections::HashSet;

fn all() -> [Permission; 17] {
    use Permission::*;
    let all = [
        Appearance,
        Interface,
        Messages,
        MessagesRead,
        MessagesKeep,
        Outgoing,
        Block,
        Presence,
        Storage,
        Network,
        Directory,
        ActivityRead,
        ViewMessages,
        ViewUsers,
        DeviceClipboard,
        DeviceOpen,
        DeviceSave,
    ];
    // Adding a permission must add it here too.
    for permission in all {
        match permission {
            Appearance | Interface | Messages | MessagesRead | MessagesKeep => {}
            Outgoing | Block | Presence | Storage | Network | Directory | ActivityRead
            | ViewMessages | ViewUsers | DeviceClipboard | DeviceOpen | DeviceSave => {}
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
    assert!(warnings(&[MessagesRead, Presence])[0].contains("show them to others"));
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

/// The manifest of a script plugin with `rest` in it, loaded and validated.
fn validated(rest: &str) -> dexcore::DexResult<dexplugin::manifest::PluginManifest> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("dexcord-plugin.toml"),
        format!(
            "name = \"o\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n{rest}"
        ),
    )
    .unwrap();
    let manifest = dexplugin::manifest::PluginManifest::load_from_dir(dir.path())?;
    manifest.validate()?;
    Ok(manifest)
}

#[test]
fn an_optional_permission_can_be_refused_and_a_required_one_cannot() {
    use dexplugin::capability::Capability;
    let manifest = validated(
        "permissions = [\"appearance\"]\noptional_permissions = [\"storage\"]\n\
         [reasons]\nappearance = \"a\"\nstorage = \"s\"\n",
    )
    .unwrap();
    assert_eq!(
        manifest.held(),
        [Permission::Appearance, Permission::Storage]
    );
    assert_eq!(manifest.capabilities, [Capability::Ui, Capability::Storage]);

    let refused = manifest.without(&[Permission::Storage, Permission::Appearance]);
    assert_eq!(refused.held(), [Permission::Appearance]);
    assert_eq!(refused.capabilities, [Capability::Ui]);
}

#[test]
fn every_permission_has_its_author_s_reason() {
    let long = "r".repeat(201);
    for rest in [
        "permissions = [\"storage\"]\n".to_string(),
        "optional_permissions = [\"storage\"]\n".to_string(),
        "[reasons]\nstorage = \"unasked\"\n".to_string(),
        format!("permissions = [\"storage\"]\n[reasons]\nstorage = \"{long}\"\n"),
        "permissions = [\"storage\"]\n[reasons]\nstorage = \"a\\nPermission:  none\"\n".to_string(),
    ] {
        assert!(validated(&rest).is_err(), "{rest}");
    }
}

#[test]
fn optional_permissions_cannot_contradict_the_required_ones() {
    let reasons =
        "[reasons]\nmessages = \"m\"\n\"messages.read\" = \"r\"\n\"messages.keep\" = \"k\"\n";
    for (required, optional) in [
        ("\"messages\"", "\"messages.read\""),
        ("\"messages.read\"", "\"messages.read\""),
        // What is required may not lean on what can be refused.
        ("\"messages.keep\"", "\"messages.read\""),
        // Nor may an optional one hold what is required, or another one.
        ("\"messages.read\"", "\"messages\""),
        ("", "\"messages\", \"messages.read\""),
    ] {
        let rest =
            format!("permissions = [{required}]\noptional_permissions = [{optional}]\n{reasons}");
        let why = validated(&rest).unwrap_err().to_string();
        assert!(!why.contains("[reasons]"), "{required} {optional}: {why}");
    }
}

#[test]
fn refusing_any_of_an_optional_permission_takes_all_it_lets() {
    use Permission::*;
    let whole =
        validated("optional_permissions = [\"messages\"]\n[reasons]\nmessages = \"m\"\n").unwrap();
    for refused in [Messages, MessagesRead, MessagesKeep] {
        let left = whole.without(&[refused]);
        assert_eq!(left.held(), []);
        assert!(left.capabilities.is_empty() && left.reasons.is_empty());
        left.validate().unwrap();
    }

    let parts = validated(
        "optional_permissions = [\"messages.read\", \"messages.keep\"]\n\
         [reasons]\n\"messages.read\" = \"r\"\n\"messages.keep\" = \"k\"\n",
    )
    .unwrap();
    assert!(allows(&parts.held(), Messages));
    assert_eq!(parts.without(&[MessagesKeep]).held(), [MessagesRead]);
    assert_eq!(parts.without(&[MessagesRead]).held(), []);
}

#[test]
fn a_reason_says_something() {
    let rest = "permissions = [\"storage\"]\n[reasons]\nstorage = \"  \"\n";
    assert!(validated(rest).is_err());
}

#[test]
fn the_type_file_names_every_permission_a_plugin_can_ask_for() {
    let types = include_str!("../../../crates/dexplugin/api/dexcord.d.ts").replace('\r', "");
    let (_, names) = types.split_once("export type PermissionName =").unwrap();
    let (names, _) = names.split_once(';').unwrap();
    for entry in PERMISSIONS
        .iter()
        .filter(|entry| entry.capability.is_some())
    {
        let listed = format!("\"{}\"", entry.name);
        assert!(names.contains(&listed), "{} is missing", entry.name);
    }
}
