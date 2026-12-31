//! Runtime tests for the Dexcord WASM component plugin host.

use dexplugin::capability::Capability;
use dexplugin::manifest::{LoadedPlugin, PluginManifest};
use dexplugin::runtime::{Budget, Ceilings, PluginRuntime, RuntimeOptions};
use std::collections::HashMap;
use std::time::Duration;
use uuid::Uuid;

fn manifest(name: &str, capabilities: &[Capability], entry: &str) -> PluginManifest {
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
        entry: entry.to_string(),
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
        manifest: manifest(name, capabilities, "init"),
        path: std::path::PathBuf::from("."),
        code: wat.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: Uuid::new_v4(),
    }
}

const EMPTY_COMPONENT: &str = r#"
(component
  (core module $m
    (func (export "init"))
  )
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
)
"#;

const LOG_IMPORT_COMPONENT: &str = r#"
(component
  (import "dexcord:plugin/log@0.1.0" (instance $log
    (export "log" (func (param "level" u32) (param "message" string)))
  ))
  (core module $m
    (func (export "init"))
  )
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
)
"#;

const HTTP_IMPORT_COMPONENT: &str = r#"
(component
  (import "dexcord:plugin/http@0.1.0" (instance $http
    (export "request" (func (param "request" string) (result string)))
  ))
  (core module $m
    (func (export "init"))
  )
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
)
"#;

const TRAPPING_COMPONENT: &str = r#"
(component
  (core module $m
    (func (export "init") unreachable)
  )
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
)
"#;

const FUEL_HOG_COMPONENT: &str = r#"
(component
  (core module $m
    (func (export "init") (loop $spin br $spin))
  )
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
)
"#;

const ADD_COMPONENT: &str = r#"
(component
  (core module $m
    (func (export "add") (param i32 i32) (result i32)
      local.get 0
      local.get 1
      i32.add)
    (func (export "init"))
    (func (export "boom") unreachable)
  )
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
  (func (export "add") (param "a" u32) (param "b" u32) (result u32)
    (canon lift (core func $i "add")))
  (func (export "boom") (canon lift (core func $i "boom")))
)
"#;

#[tokio::test]
async fn runtime_runs_minimal_component() {
    let runtime = PluginRuntime::new().unwrap();
    let plugin = loaded("minimal", &[], EMPTY_COMPONENT);
    let mut instance = runtime.instantiate(&plugin).await.unwrap();
    assert!(instance.fuel_remaining().unwrap() > 0);
    instance.refuel().unwrap();
}

#[tokio::test]
async fn runtime_always_provides_log_and_settings() {
    let runtime = PluginRuntime::new().unwrap();
    let plugin = loaded("logger", &[Capability::Gateway], LOG_IMPORT_COMPONENT);
    runtime.instantiate(&plugin).await.unwrap();

    let interfaces =
        PluginRuntime::imported_interfaces(&plugin.manifest.capabilities.iter().copied().collect());
    assert!(interfaces.contains(&"dexcord:plugin/log@0.1.0"));
    assert!(interfaces.contains(&"dexcord:plugin/settings@0.1.0"));
}

#[tokio::test]
async fn runtime_blocks_interface_without_capability() {
    let runtime = PluginRuntime::new().unwrap();
    let plugin = loaded("no-http", &[Capability::Gateway], HTTP_IMPORT_COMPONENT);

    let err = runtime.instantiate(&plugin).await.unwrap_err();
    assert!(
        err.to_string().contains("http"),
        "expected missing http interface, got: {err}"
    );

    let plugin_with_http = loaded("with-http", &[Capability::Http], HTTP_IMPORT_COMPONENT);
    runtime.instantiate(&plugin_with_http).await.unwrap();
}

#[tokio::test]
async fn runtime_rejects_native_capabilities_in_safe_mode() {
    let runtime = PluginRuntime::new().unwrap();
    let plugin = loaded("native-plugin", &[Capability::Native], EMPTY_COMPONENT);
    let err = runtime.instantiate(&plugin).await.unwrap_err();
    assert!(err.to_string().contains("cannot run in this mode"), "{err}");

    let native_runtime = PluginRuntime::with_options(RuntimeOptions {
        native_enabled: true,
        ..RuntimeOptions::default()
    })
    .unwrap();
    native_runtime.instantiate(&plugin).await.unwrap();
}

#[tokio::test]
async fn runtime_isolates_traps_and_stays_usable() {
    let runtime = PluginRuntime::new().unwrap();
    let plugin = loaded("trap", &[], TRAPPING_COMPONENT);
    let err = runtime.instantiate(&plugin).await.unwrap_err();
    assert!(err.to_string().contains("trapped"), "{err}");

    // The runtime (engine) must survive a trapped plugin.
    let healthy = loaded("healthy", &[], EMPTY_COMPONENT);
    runtime.instantiate(&healthy).await.unwrap();
}

#[tokio::test]
async fn runtime_enforces_fuel_limit() {
    let runtime = PluginRuntime::with_options(RuntimeOptions {
        native_enabled: false,
        fuel_limit: 10_000,
        ..RuntimeOptions::default()
    })
    .unwrap();
    let plugin = loaded("spin", &[], FUEL_HOG_COMPONENT);
    let err = runtime.instantiate(&plugin).await.unwrap_err();
    assert!(
        err.to_string().to_lowercase().contains("fuel"),
        "expected fuel exhaustion, got: {err}"
    );
}

#[tokio::test]
async fn runtime_calls_exports_and_isolates_export_traps() {
    let runtime = PluginRuntime::new().unwrap();
    let plugin = loaded("math", &[], ADD_COMPONENT);
    let mut instance = runtime.instantiate(&plugin).await.unwrap();

    let sum = instance
        .call::<(u32, u32), (u32,)>("add", (2, 3))
        .await
        .unwrap();
    assert_eq!(sum, (5,));

    let err = instance.call::<(), ()>("boom", ()).await.unwrap_err();
    assert!(err.to_string().contains("trapped"), "{err}");
}

#[tokio::test]
async fn runtime_exposes_initial_settings_snapshot() {
    let runtime = PluginRuntime::new().unwrap();
    let plugin = loaded("settings", &[], EMPTY_COMPONENT);
    let mut settings = HashMap::new();
    settings.insert("theme".to_string(), "dark".to_string());

    let instance = runtime
        .instantiate_with_settings(&plugin, settings.clone())
        .await
        .unwrap();
    assert_eq!(instance.settings(), settings);
    assert!(instance.storage().is_empty());
}

/// A table costs the host memory for every element, which fuel does not count.
const HUGE_TABLE_COMPONENT: &str = r#"
(component
  (core module $m
    (table 100000000 funcref)
    (func (export "init"))
  )
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
)
"#;

/// `work` returns at once and does its work in `post-return`.
const AFTERWARDS_COMPONENT: &str = r#"
(component
  (core module $m
    (func (export "init"))
    (func (export "work"))
    (func (export "after")
      (local $i i32)
      (loop $more
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br_if $more (i32.lt_u (local.get $i) (i32.const 3000000)))))
  )
  (core instance $i (instantiate $m))
  (func (export "init") (canon lift (core func $i "init")))
  (func (export "work") (canon lift (core func $i "work") (post-return (core func $i "after"))))
)
"#;

#[tokio::test]
async fn runtime_counts_tables_as_memory() {
    let runtime = PluginRuntime::new().unwrap();
    let plugin = loaded("tables", &[], HUGE_TABLE_COMPONENT);
    assert!(runtime.instantiate(&plugin).await.is_err());
    assert_eq!(runtime.options().budget.memory_held(), 0);
}

#[tokio::test]
async fn runtime_counts_the_time_of_post_return() {
    let budget = Budget::new(Ceilings {
        time: Duration::from_millis(100),
        window: Duration::from_secs(3600),
        ..Ceilings::default()
    });
    let options = RuntimeOptions {
        budget,
        ..RuntimeOptions::default()
    };
    let runtime = PluginRuntime::with_options(options).unwrap();
    let plugin = loaded("after", &[], AFTERWARDS_COMPONENT);
    let mut instance = runtime.instantiate(&plugin).await.unwrap();
    for _ in 0..500 {
        if instance.waits() {
            return;
        }
        instance.call::<(), ()>("work", ()).await.unwrap();
    }
    panic!("the work done after returning was not counted");
}
