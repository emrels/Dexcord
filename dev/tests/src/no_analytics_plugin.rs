//! The bundled no-analytics plugin, run through the proxy interceptor.
//!
//! Needs the built component:
//! `DEXCORD_NO_ANALYTICS=<path to component> cargo test -- --ignored no_analytics`

use dexplugin::capability::Capability;
use dexplugin::manifest::{LoadedPlugin, PluginManifest};
use dexplugin::runtime::PluginRuntime;
use dexproxy::{PluginProxyInterceptor, ProxyInterceptor, RestRequest, RestRequestAction};
use std::collections::HashMap;
use std::path::PathBuf;

async fn run(uri: &str, settings: &[(&str, &str)]) -> RestRequestAction {
    run_with(uri, settings, b"private usage data").await
}

async fn run_with(uri: &str, settings: &[(&str, &str)], body: &[u8]) -> RestRequestAction {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dexcord-no-analytics");
    let manifest = PluginManifest::load_from_dir(&dir).unwrap();
    assert!(manifest.capabilities.contains(&Capability::Rest));
    let component = std::env::var("DEXCORD_NO_ANALYTICS").unwrap();
    let plugin = LoadedPlugin {
        manifest,
        path: dir,
        code: std::fs::read(component).unwrap(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(
        PluginRuntime::new()
            .unwrap()
            .instantiate_with_settings(&plugin, owned(settings))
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
            body: body.to_vec(),
        })
        .await
}

fn owned(settings: &[(&str, &str)]) -> HashMap<String, String> {
    settings
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

#[tokio::test]
#[ignore = "needs the built plugin component"]
async fn no_analytics_empties_only_analytics_uploads() {
    let RestRequestAction::Modify(science) = run("/api/v9/science", &[]).await else {
        panic!("expected a modified request");
    };
    assert_eq!(science.body, br#"{"events":[]}"#);
    assert!(!science.headers.contains_key("content-encoding"));

    match run("/api/v9/channels/1/messages", &[]).await {
        RestRequestAction::Modify(other) => assert_eq!(other.body, b"private usage data"),
        RestRequestAction::Pass => {}
        _ => panic!("unrelated request must go through unchanged"),
    }
}

#[tokio::test]
#[ignore = "needs the built plugin component"]
async fn a_switched_off_upload_goes_through() {
    let off = [("science", "false")];
    match run("/api/v9/science", &off).await {
        RestRequestAction::Modify(science) => assert_eq!(science.body, b"private usage data"),
        RestRequestAction::Pass => {}
        _ => panic!("a switched off upload must go through unchanged"),
    }
    let RestRequestAction::Modify(metrics) = run("/api/v9/metrics", &off).await else {
        panic!("expected a modified request");
    };
    assert_eq!(metrics.body, br#"{"metrics":[]}"#);
}

#[tokio::test]
#[ignore = "needs the built plugin component"]
async fn an_upload_keeps_only_its_token() {
    let body = br#"{"token":"t","events":[{"type":"private"}],"other":1}"#;
    let RestRequestAction::Modify(science) = run_with("/api/v9/science", &[], body).await else {
        panic!("expected a modified request");
    };
    let sent: serde_json::Value = serde_json::from_slice(&science.body).unwrap();
    assert_eq!(sent, serde_json::json!({ "events": [], "token": "t" }));
}
