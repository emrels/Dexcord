//! Capability tests for Dexcord product crates.

use dexplugin::capability::{Capability, CapabilityError, CapabilitySet, RiskLevel};
use std::str::FromStr;

#[test]
fn capability_serde_kebab_case() {
    let gateway = Capability::Gateway;
    let json = serde_json::to_string(&gateway).unwrap();
    assert_eq!(json, "\"gateway\"");

    let rest = Capability::Rest;
    let json = serde_json::to_string(&rest).unwrap();
    assert_eq!(json, "\"rest\"");

    let web_socket = Capability::WebSocket;
    let json = serde_json::to_string(&web_socket).unwrap();
    assert_eq!(json, "\"web-socket\"");

    let ui = Capability::Ui;
    let json = serde_json::to_string(&ui).unwrap();
    assert_eq!(json, "\"ui\"");

    let native = Capability::Native;
    let json = serde_json::to_string(&native).unwrap();
    assert_eq!(json, "\"native\"");

    let http = Capability::Http;
    let json = serde_json::to_string(&http).unwrap();
    assert_eq!(json, "\"http\"");

    let storage = Capability::Storage;
    let json = serde_json::to_string(&storage).unwrap();
    assert_eq!(json, "\"storage\"");

    let timers = Capability::Timers;
    let json = serde_json::to_string(&timers).unwrap();
    assert_eq!(json, "\"timers\"");
}

#[test]
fn capability_deserialize_from_kebab_case() {
    let gateway: Capability = serde_json::from_str("\"gateway\"").unwrap();
    assert_eq!(gateway, Capability::Gateway);

    let web_socket: Capability = serde_json::from_str("\"web-socket\"").unwrap();
    assert_eq!(web_socket, Capability::WebSocket);
}

#[test]
fn capability_risk_level_mapping() {
    assert_eq!(Capability::Gateway.risk_level(), RiskLevel::Low);
    assert_eq!(Capability::Rest.risk_level(), RiskLevel::Low);
    assert_eq!(Capability::Http.risk_level(), RiskLevel::Low);
    assert_eq!(Capability::Storage.risk_level(), RiskLevel::Low);
    assert_eq!(Capability::Timers.risk_level(), RiskLevel::Low);
    assert_eq!(Capability::WebSocket.risk_level(), RiskLevel::Medium);
    assert_eq!(Capability::Ui.risk_level(), RiskLevel::High);
    assert_eq!(Capability::Native.risk_level(), RiskLevel::Critical);
}

#[test]
fn capability_proxy_mode_excludes_native_access() {
    let proxy_caps = Capability::proxy_mode();
    assert!(proxy_caps.contains(&Capability::Gateway));
    assert!(proxy_caps.contains(&Capability::Rest));
    assert!(proxy_caps.contains(&Capability::Http));
    assert!(proxy_caps.contains(&Capability::Storage));
    assert!(proxy_caps.contains(&Capability::Timers));
    assert!(proxy_caps.contains(&Capability::WebSocket));
    // Drawing is described by the plugin and done by the native layer.
    assert!(proxy_caps.contains(&Capability::Ui));
    assert!(!proxy_caps.contains(&Capability::Native));
}

#[test]
fn capability_native_required_only_native() {
    let native_caps = Capability::native_required();
    assert_eq!(native_caps.len(), 1);
    assert!(native_caps.contains(&Capability::Native));
}

#[test]
fn capability_set_basic_operations() {
    let mut set = CapabilitySet::new();
    assert!(set.is_empty());
    assert_eq!(set.len(), 0);

    set.add(Capability::Gateway);
    assert!(!set.is_empty());
    assert_eq!(set.len(), 1);
    assert!(set.has(Capability::Gateway));
    assert!(!set.has(Capability::Rest));

    set.add(Capability::Rest);
    assert_eq!(set.len(), 2);
    assert!(set.has(Capability::Rest));

    set.remove(Capability::Gateway);
    assert_eq!(set.len(), 1);
    assert!(!set.has(Capability::Gateway));
    assert!(set.has(Capability::Rest));
}

#[test]
fn capability_set_from_iter_trait() {
    let set: CapabilitySet = [Capability::Gateway, Capability::Rest, Capability::Http]
        .into_iter()
        .collect();

    assert_eq!(set.len(), 3);
    assert!(set.has(Capability::Gateway));
    assert!(set.has(Capability::Rest));
    assert!(set.has(Capability::Http));
}

#[test]
fn capability_set_iteration() {
    let set: CapabilitySet = [Capability::Gateway, Capability::Rest]
        .into_iter()
        .collect();
    let caps: Vec<_> = set.iter().collect();
    assert_eq!(caps.len(), 2);
    assert!(caps.contains(&Capability::Gateway));
    assert!(caps.contains(&Capability::Rest));
}

#[test]
fn capability_set_check_availability_safe_mode() {
    let set: CapabilitySet = [Capability::Gateway, Capability::Rest]
        .into_iter()
        .collect();
    assert!(set.check_availability(false).is_ok());

    let set: CapabilitySet = [Capability::Ui].into_iter().collect();
    assert!(set.check_availability(false).is_ok());

    let set: CapabilitySet = [Capability::Native].into_iter().collect();
    assert!(set.check_availability(false).is_err());

    let set: CapabilitySet = [Capability::Ui, Capability::Native].into_iter().collect();
    assert!(set.check_availability(true).is_ok());
}

#[test]
fn capability_from_str_valid() {
    assert_eq!(
        Capability::from_str("gateway").unwrap(),
        Capability::Gateway
    );
    assert_eq!(
        Capability::from_str("GATEWAY").unwrap(),
        Capability::Gateway
    );
    assert_eq!(Capability::from_str("rest").unwrap(), Capability::Rest);
    assert_eq!(Capability::from_str("ui").unwrap(), Capability::Ui);
    assert_eq!(Capability::from_str("native").unwrap(), Capability::Native);
    assert_eq!(Capability::from_str("http").unwrap(), Capability::Http);
    assert_eq!(
        Capability::from_str("storage").unwrap(),
        Capability::Storage
    );
    assert_eq!(Capability::from_str("timers").unwrap(), Capability::Timers);
    assert_eq!(
        Capability::from_str("websocket").unwrap(),
        Capability::WebSocket
    );
}

#[test]
fn capability_from_str_invalid() {
    let err = Capability::from_str("invalid").unwrap_err();
    assert!(
        matches!(err, dexplugin::capability::CapabilityError::Unknown { name } if name == "invalid")
    );
}
