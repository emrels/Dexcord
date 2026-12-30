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
        about: Default::default(),
        author: None,
        repository: None,
        capabilities: capabilities.to_vec(),
        api: None,
        main: None,
        permissions: Vec::new(),
        optional_permissions: Vec::new(),
        reasons: Default::default(),
        entry: "init".to_string(),
        wasm_file: None,
        min_api_version: "0.1.0".to_string(),
        max_api_version: None,
        settings_schema: None,
        settings_version: 1,
        default_settings: None,
        enabled_by_default: true,
    }
}

fn loaded(name: &str, capabilities: &[Capability], wat: &str) -> LoadedPlugin {
    LoadedPlugin {
        manifest: manifest(name, capabilities),
        path: PathBuf::from("."),
        code: wat.as_bytes().to_vec(),
        modules: Default::default(),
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
async fn a_plugin_cannot_replace_a_binary_gateway_frame() {
    let interceptor = interceptor_for(PRESERVE_BINARY_COMPONENT).await;
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Binary(b"compressed".to_vec().into()),
        })
        .await;

    match action {
        InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Binary(bytes)) => {
            assert_eq!(bytes.as_slice(), b"compressed");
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
async fn interceptor_ignores_invalid_base64_and_keeps_ping_frame() {
    let interceptor = interceptor_for(INVALID_BASE64_COMPONENT).await;
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Ping(b"hello".to_vec().into()),
        })
        .await;

    match action {
        InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Ping(bytes)) => {
            assert_eq!(bytes.as_slice(), b"hello");
        }
        other => panic!("expected unchanged Ping frame, got {other:?}"),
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
        code: wasm_bytes,
        modules: Default::default(),
        enabled: true,
        instance_id: Uuid::new_v4(),
    };
    let runtime = PluginRuntime::new().expect("runtime");
    let instance = runtime
        .instantiate(&plugin)
        .await
        .expect("instantiate fixture");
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
            assert_eq!(
                value.get("dexcord_test").and_then(|v| v.as_bool()),
                Some(true)
            );
        }
        other => panic!("expected modified Text frame, got {other:?}"),
    }

    for (direction, payload) in [
        (
            GatewayDirection::ClientToServer,
            "{\"op\":41,\"d\":\"session\"}",
        ),
        (
            GatewayDirection::ClientToServer,
            "{\"op\":0,\"t\":\"TYPING_START\"}",
        ),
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
        (
            GatewayDirection::ClientToServer,
            "{\"op\":0,\"t\":\"READY\"}",
        ),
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

#[tokio::test]
async fn logger_plugin_component_loads_and_handles_gateway_frames() {
    let Ok(component_path) = std::env::var("DEXCORD_LOGGER_WASM") else {
        eprintln!("DEXCORD_LOGGER_WASM not set; skipping built component check");
        return;
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dexcord-logger");
    let manifest = PluginManifest::load_from_dir(&dir).expect("load logger plugin manifest");
    let wasm_bytes = std::fs::read(&component_path).expect("read logger component");
    let plugin = LoadedPlugin {
        manifest,
        path: PathBuf::from(&component_path),
        code: wasm_bytes,
        modules: Default::default(),
        enabled: true,
        instance_id: Uuid::new_v4(),
    };
    let runtime = PluginRuntime::new().expect("runtime");
    let instance = runtime
        .instantiate(&plugin)
        .await
        .expect("instantiate logger component");
    let manifest_name = instance.manifest_name().to_string();
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(instance);
    let interceptor = Arc::new(interceptor);

    // Test that logger plugin passes through gateway frames unmodified
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ClientToServer,
            frame: tokio_tungstenite::tungstenite::Message::Text("{\"op\":1}".to_string()),
        })
        .await;
    match action {
        InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Text(text)) => {
            assert_eq!(text, "{\"op\":1}");
        }
        other => panic!("expected unmodified Text frame, got {other:?}"),
    }

    // Test binary frame preservation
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

    // Test that init was called (no trap)
    assert_eq!(manifest_name, "dexcord-logger");
}

#[tokio::test]
async fn interceptor_hot_reload_add_remove_plugins() {
    // Create interceptor with no plugins
    let mut interceptor = PluginProxyInterceptor::new();
    assert!(interceptor.plugin_names().is_empty());

    // Add first plugin (suppress component)
    let runtime = PluginRuntime::new().expect("runtime");
    let plugin1 = loaded(
        "suppress-plugin",
        &[Capability::Gateway],
        SUPPRESS_COMPONENT,
    );
    let instance1 = runtime
        .instantiate(&plugin1)
        .await
        .expect("instantiate plugin 1");
    interceptor.add_plugin(instance1);

    // Verify plugin is loaded
    let names = interceptor.plugin_names();
    assert_eq!(names.len(), 1);
    assert_eq!(names[0], "suppress-plugin");

    // Verify suppression works
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Text("test".to_string()),
        })
        .await;
    assert!(matches!(action, InterceptAction::Suppress));

    // Add second plugin (modify component)
    let plugin2 = loaded("modify-plugin", &[Capability::Gateway], MODIFY_COMPONENT);
    let instance2 = runtime
        .instantiate(&plugin2)
        .await
        .expect("instantiate plugin 2");
    interceptor.add_plugin(instance2);

    // Verify both plugins loaded
    let names = interceptor.plugin_names();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"suppress-plugin".to_string()));
    assert!(names.contains(&"modify-plugin".to_string()));

    // First plugin (suppress) should still suppress
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Text("test".to_string()),
        })
        .await;
    assert!(matches!(action, InterceptAction::Suppress));

    // Remove first plugin
    let removed = interceptor.remove_plugin("suppress-plugin");
    assert!(removed);

    // Verify only second plugin remains
    let names = interceptor.plugin_names();
    assert_eq!(names.len(), 1);
    assert_eq!(names[0], "modify-plugin");

    // Now modify-plugin should modify the frame (not suppress)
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

    // Remove non-existent plugin should return false
    let removed = interceptor.remove_plugin("non-existent");
    assert!(!removed);

    // Remove second plugin
    let removed = interceptor.remove_plugin("modify-plugin");
    assert!(removed);

    // Verify no plugins left
    assert!(interceptor.plugin_names().is_empty());

    // Frames should pass through unmodified when no plugins
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: tokio_tungstenite::tungstenite::Message::Text("{\"op\":0}".to_string()),
        })
        .await;
    match action {
        InterceptAction::Modify(tokio_tungstenite::tungstenite::Message::Text(text)) => {
            assert_eq!(text, "{\"op\":0}");
        }
        other => panic!("expected unmodified Text frame, got {other:?}"),
    }
}

/// Traps on an empty payload and passes anything else on as `SUPPRESS` does.
const TRAPPING_COMPONENT: &str = r#"
(component
  (core module $m
    (memory (export "memory") 1)
    (func (export "init"))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      i32.const 64)
    (func (export "on-gateway-message") (param i32 i32 i32 i32) (result i32)
      local.get 3
      i32.eqz
      if
        unreachable
      end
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

#[tokio::test]
async fn a_trapped_plugin_is_restarted_until_it_keeps_failing() {
    let runtime = PluginRuntime::new().unwrap();
    let plugin = loaded("trapping", &[Capability::Gateway], TRAPPING_COMPONENT);
    let mut instance = runtime.instantiate(&plugin).await.unwrap();

    assert!(instance.on_gateway_message("c2s", "").await.is_err());
    assert_eq!(instance.on_gateway_message("c2s", "x").await.unwrap(), "");

    for _ in 0..3 {
        assert!(instance.on_gateway_message("c2s", "").await.is_err());
    }
    assert!(instance.on_gateway_message("c2s", "x").await.is_err());
}

#[tokio::test]
async fn syncing_starts_and_stops_plugins_on_a_shared_interceptor() {
    let wanted = |names: &[&str]| {
        names
            .iter()
            .map(|name| {
                (
                    loaded(name, &[Capability::Gateway], SUPPRESS_COMPONENT),
                    Default::default(),
                )
            })
            .collect::<Vec<_>>()
    };
    let interceptor = Arc::new(
        PluginProxyInterceptor::from_plugins(wanted(&["one"]))
            .await
            .unwrap(),
    );

    // An update that cannot start leaves the running version in place.
    let broken = loaded("one", &[Capability::Gateway], "(not wasm");
    interceptor
        .sync(vec![(broken, Default::default())])
        .await
        .unwrap();
    assert_eq!(interceptor.plugin_names(), ["one"]);

    interceptor.sync(wanted(&["one", "two"])).await.unwrap();
    assert_eq!(interceptor.plugin_names(), ["one", "two"]);
    interceptor.sync(wanted(&[])).await.unwrap();
    assert!(interceptor.plugin_names().is_empty());
}

#[tokio::test]
async fn a_watched_interceptor_follows_installs_and_switches() {
    let data = tempfile::tempdir().unwrap();
    let interceptor = Arc::new(PluginProxyInterceptor::new());
    let watcher = tokio::spawn(dexcli::watch_plugins(
        data.path().to_path_buf(),
        dexcli::plugin_stamp(data.path()),
        interceptor.clone(),
    ));
    let settle = |wanted: usize| {
        let interceptor = interceptor.clone();
        async move {
            for _ in 0..100 {
                if interceptor.plugin_names().len() == wanted {
                    return true;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            false
        }
    };

    let dir = data.path().join("plugins").join("live");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.wasm"), SUPPRESS_COMPONENT).unwrap();
    std::fs::write(
        dir.join("dexcord-plugin.toml"),
        "name = \"live\"\nversion = \"0.1.0\"\ndescription = \"Test\"\n\
         capabilities = [\"gateway\"]\n",
    )
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
    assert!(interceptor.plugin_names().is_empty(), "not accepted yet");
    crate::dexcli_plugins::accept(data.path(), "live");
    assert!(settle(1).await, "accepted plugin not started");

    dexcli::open_plugin_loader(data.path())
        .unwrap()
        .disable("live")
        .unwrap();
    assert!(settle(0).await, "disabled plugin still running");
    crate::dexcli_plugins::accept(data.path(), "live");
    assert!(settle(1).await, "accepting again switches it on");
    dexcli::open_plugin_loader(data.path())
        .unwrap()
        .revoke("live")
        .unwrap();
    assert!(settle(0).await, "revoked plugin still running");
    watcher.abort();
}
