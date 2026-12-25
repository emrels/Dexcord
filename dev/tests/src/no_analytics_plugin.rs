//! The bundled no-analytics plugin, run through the proxy interceptor.
//!
//! Needs the built component:
//! `DEXCORD_NO_ANALYTICS=<path to component> cargo test -- --ignored no_analytics`

use dexplugin::capability::Capability;
use dexplugin::manifest::{LoadedPlugin, PluginManifest};
use dexplugin::runtime::PluginRuntime;
use dexproxy::{PluginProxyInterceptor, ProxyInterceptor, RestRequest, RestRequestAction};
use std::path::PathBuf;

async fn run(uri: &str) -> RestRequestAction {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dexcord-no-analytics");
    let manifest = PluginManifest::load_from_dir(&dir).unwrap();
    assert!(manifest.capabilities.contains(&Capability::Rest));
    let component = std::env::var("DEXCORD_NO_ANALYTICS").unwrap();
    let plugin = LoadedPlugin {
        manifest,
        path: dir,
        wasm_bytes: std::fs::read(component).unwrap(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(
        PluginRuntime::new()
            .unwrap()
            .instantiate(&plugin)
            .await
            .unwrap(),
    );
    let mut headers = http::HeaderMap::new();
    headers.insert("content-encoding", "gzip".parse().unwrap());
    interceptor
        .on_rest_request(RestRequest {
            method: "POST".into(),
            uri: uri.into(),
            host: "discord.com".into(),
            headers,
            body: b"private usage data".to_vec(),
        })
        .await
}

#[tokio::test]
#[ignore = "needs the built plugin component"]
async fn no_analytics_empties_only_analytics_uploads() {
    let RestRequestAction::Modify(science) = run("/api/v9/science").await else {
        panic!("expected a modified request");
    };
    assert_eq!(science.body, br#"{"events":[]}"#);
    assert!(!science.headers.contains_key("content-encoding"));

    match run("/api/v9/channels/1/messages").await {
        RestRequestAction::Modify(other) => assert_eq!(other.body, b"private usage data"),
        RestRequestAction::Pass => {}
        _ => panic!("unrelated request must go through unchanged"),
    }
}
