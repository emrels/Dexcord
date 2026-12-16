//! Tests for the bundled gateway test fixture plugin and the proxy
//! interceptor's modification/suppression bridge.

use dexplugin::capability::Capability;
use dexplugin::manifest::{LoadedPlugin, PluginManifest};
use dexplugin::runtime::{PluginRuntime, WIT_VERSION};
use dexproxy::{
    GatewayDirection, GatewayMessage, InterceptAction, PluginProxyInterceptor, ProxyInterceptor,
};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

const SUPPRESS_COMPONENT: &str = r#"
(component
  (core module $m
    (memory (export "memory") 1)
    (func (export "init"))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      i32.const 64)
    (func (export "on-gateway-message") (param i32 i32 i32 i32) (result i32)
      i32.const 0))
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
  (func (export "on-gateway-message")
    (param "direction" string)
    (param "payload" string)
    (result string)
    (canon lift (core func $i "on-gateway-message")
      (memory (core memory $i "memory"))
      (realloc (core func $i "realloc")))))
"#;

const MODIFY_COMPONENT: &str = r#"
(component
  (core module $m
    (memory (export "memory") 1)
    (data (i32.const 8) "{\"op\":11,\"dexcord_test\":true}")
    (func (export "init"))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      i32.const 64)
    (func (export "on-gateway-message") (param i32 i32 i32 i32) (result i32)
      i32.const 0
      i32.const 8
      i32.store
      i32.const 4
      i32.const 29
      i32.store
      i32.const 0))
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
  (func (export "on-gateway-message")
    (param "direction" string)
    (param "payload" string)
    (result string)
    (canon lift (core func $i "on-gateway-message")
      (memory (core memory $i "memory"))
      (realloc (core func $i "realloc")))))
"#;

const PRESERVE_BINARY_COMPONENT: &str = r#"
(component
  (core module $m
    (memory (export "memory") 1)
    (data (i32.const 8) "aGVsbG8=")
    (func (export "init"))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      i32.const 64)
    (func (export "on-gateway-message") (param i32 i32 i32 i32) (result i32)
      i32.const 0
      i32.const 8
      i32.store
      i32.const 4
      i32.const 8
      i32.store
      i32.const 0))
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
  (func (export "on-gateway-message")
    (param "direction" string)
    (param "payload" string)
    (result string)
    (canon lift (core func $i "on-gateway-message")
      (memory (core memory $i "memory"))
      (realloc (core func $i "realloc")))))
"#;

const INVALID_BASE64_COMPONENT: &str = r#"
(component
  (core module $m
    (memory (export "memory") 1)
    (data (i32.const 8) "!!!")
    (func (export "init"))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      i32.const 64)
    (func (export "on-gateway-message") (param i32 i32 i32 i32) (result i32)
      i32.const 0
      i32.const 8
      i32.store
      i32.const 4
      i32.const 3
      i32.store
      i32.const 0))
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
  (func (export "on-gateway-message")
    (param "direction" string)
    (param "payload" string)
    (result string)
    (canon lift (core func $i "on-gateway-message")
      (memory (core memory $i "memory"))
      (realloc (core func $i "realloc")))))
"#;

fn manifest(name: &str, capabilities: &[Capability]) -> PluginManifest {
    PluginManifest {
        name: name.to_string(),
        version: "0.1.0".to_string(),
        description: "test".to_string(),
        author: None,
        repository: None,
        capabilities: capabilities.to_vec(),
        entry: "init".to_string(),
        wasm_file: None,
        min_api_version: "0.1.0".to_string(),
        max_api_version: None,
        settings_schema: None,
        default_settings: None,
        enabled_by_default: true,
    }
}

fn loaded(name: &str, capabilities: &[Capability], wat: &str) -> LoadedPlugin {
    LoadedPlugin {
        manifest: manifest(name, capabilities),
        path: PathBuf::from("."),
        wasm_bytes: wat.as_bytes().to_vec(),
        enabled: true,
        instance_id: Uuid::new_v4(),
    }
}

async fn interceptor_for(wat: &str) -> Arc<PluginProxyInterceptor> {
    let runtime = PluginRuntime::new().expect("runtime");
    let plugin = loaded("gateway-bridge", &[Capability::Gateway], wat);
    let instance = runtime.instantiate(&plugin).await.expect("instantiate");
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(instance);
    Arc::new(interceptor)
}

#[test]
fn gateway_test_plugin_manifest_is_valid_and_gateway_capable() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dexcord-gateway-test");
    let manifest = PluginManifest::load_from_dir(&dir).expect("load plugin manifest");

    manifest.validate().expect("valid manifest");
    assert!(manifest.is_compatible(WIT_VERSION));
    assert!(manifest.capabilities.contains(&Capability::Gateway));
    assert_eq!(manifest.entry_function(), "init");
}

#[tokio::test]
async fn interceptor_suppresses_gateway_frame_from_plugin() {
    let interceptor = interceptor_for(SUPPRESS_COMPONENT).await;
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Text(
                "{\"op\":0,\"t\":\"TYPING_START\"}".to_string(),
            ),
        })
        .await;

    assert!(matches!(action, InterceptAction::Suppress));
}

#[tokio::test]
async fn interceptor_preserves_binary_gateway_frame_from_plugin() {
    let interceptor = interceptor_for(PRESERVE_BINARY_COMPONENT).await;
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Binary(b"hello".to_vec().into()),
        })
        .await;

    match action {
        InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Binary(bytes)) => {
            assert_eq!(bytes.as_slice(), b"hello");
        }
        other => panic!("expected preserved Binary frame, got {other:?}"),
    }
}

#[tokio::test]
async fn interceptor_modifies_gateway_frame_from_plugin() {
    let interceptor = interceptor_for(MODIFY_COMPONENT).await;
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Text("{\"op\":11}".to_string()),
        })
        .await;

    match action {
        InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Text(text)) => {
            assert_eq!(text, "{\"op\":11,\"dexcord_test\":true}");
        }
        other => panic!("expected modified Text frame, got {other:?}"),
    }
}

#[tokio::test]
async fn interceptor_keeps_empty_ping_frame_when_plugin_returns_empty() {
    let interceptor = interceptor_for(SUPPRESS_COMPONENT).await;
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Ping(Vec::new().into()),
        })
        .await;

    match action {
        InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Ping(bytes)) => {
            assert!(bytes.is_empty());
        }
        other => panic!("expected preserved empty Ping frame, got {other:?}"),
    }
}

#[tokio::test]
async fn interceptor_ignores_invalid_base64_and_keeps_binary_frame() {
    let interceptor = interceptor_for(INVALID_BASE64_COMPONENT).await;
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Binary(b"hello".to_vec().into()),
        })
        .await;

    match action {
        InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Binary(bytes)) => {
            assert_eq!(bytes.as_slice(), b"hello");
        }
        other => panic!("expected unchanged Binary frame, got {other:?}"),
    }
}

#[tokio::test]
async fn gateway_test_plugin_component_modifies_and_suppresses_c2s_frames() {
    let Ok(component_path) = std::env::var("DEXCORD_GATEWAY_TEST_WASM") else {
        eprintln!("DEXCORD_GATEWAY_TEST_WASM not set; skipping built component check");
        return;
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dexcord-gateway-test");
    let manifest = PluginManifest::load_from_dir(&dir).expect("load plugin manifest");
    let wasm_bytes = std::fs::read(&component_path).expect("read gateway test component");
    let plugin = LoadedPlugin {
        manifest,
        path: PathBuf::from(&component_path),
        wasm_bytes,
        enabled: true,
        instance_id: Uuid::new_v4(),
    };
    let runtime = PluginRuntime::new().expect("runtime");
    let instance = runtime.instantiate(&plugin).await.expect("instantiate fixture");
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(instance);
    let interceptor = Arc::new(interceptor);

    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ClientToServer,
            frame: tokio_tungstenite::tungstenite::Message::Text(
                "{\"op\":40,\"d\":123}".to_string(),
            ),
        })
        .await;
    match action {
        InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Text(text)) => {
            let value: serde_json::Value = serde_json::from_str(&text).expect("modified JSON");
            assert_eq!(value.get("op").and_then(|v| v.as_u64()), Some(40));
            assert_eq!(value.get("d").and_then(|v| v.as_u64()), Some(123));
            assert_eq!(value.get("dexcord_test").and_then(|v| v.as_bool()), Some(true));
        }
        other => panic!("expected modified Text frame, got {other:?}"),
    }

    for (direction, payload) in [
        (GatewayDirection::ClientToServer, "{\"op\":41,\"d\":\"session\"}"),
        (GatewayDirection::ClientToServer, "{\"op\":0,\"t\":\"TYPING_START\"}"),
    ] {
        let action = interceptor
            .on_gateway_message(GatewayMessage {
                direction,
                frame: tokio_tungstenite::tungstenite::Message::Text(payload.to_string()),
            })
            .await;
        assert!(
            matches!(action, InterceptAction::Suppress),
            "expected suppressed frame for {payload}, got {action:?}"
        );
    }

    for (direction, payload) in [
        (GatewayDirection::ServerToClient, "{\"op\":40,\"d\":123}"),
        (GatewayDirection::ClientToServer, "{\"op\":0,\"t\":\"READY\"}"),
    ] {
        let action = interceptor
            .on_gateway_message(GatewayMessage {
                direction,
                frame: tokio_tungstenite::tungstenite::Message::Text(payload.to_string()),
            })
            .await;
        match action {
            InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Text(text)) => {
                assert_eq!(text, payload);
            }
            other => panic!("expected unchanged Text frame for {payload}, got {other:?}"),
        }
    }
}
