//! What a script plugin is told as it is stopped, and when. The tests that run
//! one need the built engine (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::script_plugins::{manifest, start};
use dexcli::{granted_permissions, open_plugin_loader};
use dexplugin::capability::Permission;
use dexplugin::manifest::LoadedPlugin;
use dexplugin::runtime::GATEWAY_MESSAGE_EXPORT;
use dexproxy::PluginProxyInterceptor;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;
use tokio::time::advance;

const SECOND: Duration = Duration::from_secs(1);

/// Counts its stops, and notes at its start how many there had been.
const COUNTING: &str = r#"export default (dx) => {
    const stops = dx.storage.get("stops") ?? 0;
    dx.storage.set("seen", stops);
    dx.on("stop", () => dx.storage.set("stops", stops + 1));
};"#;

/// `demo` in `folder` with the permission to store, running `source`.
fn plugin(folder: &Path, source: &str) -> LoadedPlugin {
    LoadedPlugin {
        manifest: manifest(r#""storage""#, "").unwrap(),
        path: folder.to_path_buf(),
        code: source.as_bytes().to_vec(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    }
}

fn set(key: &str) -> HashMap<String, String> {
    HashMap::from([("key".to_string(), key.to_string())])
}

/// What the user grants `demo`.
fn granted(permissions: &[Permission]) -> HashMap<String, Vec<Permission>> {
    HashMap::from([("demo".to_string(), permissions.to_vec())])
}

fn stored(folder: &Path) -> String {
    std::fs::read_to_string(folder.join("storage.json")).unwrap()
}

async fn running(folder: &Path, source: &str) -> PluginProxyInterceptor {
    let interceptor = PluginProxyInterceptor::new().with_storage_on_disk();
    let wanted = vec![(plugin(folder, source), set("a"))];
    interceptor.sync(wanted).await.unwrap();
    interceptor
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_is_told_when_it_is_switched_off() {
    let folder = tempfile::tempdir().unwrap();
    let interceptor = running(folder.path(), COUNTING).await;
    let grant = granted(&[Permission::Storage]);
    interceptor.sync_granted(vec![], &grant).await.unwrap();
    assert!(interceptor.plugin_names().is_empty());
    assert_eq!(stored(folder.path()), r#"{"seen":0,"stops":1}"#);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_is_not_told_when_a_right_was_taken_or_it_is_gone() {
    for grant in [granted(&[]), HashMap::new()] {
        let folder = tempfile::tempdir().unwrap();
        let interceptor = running(folder.path(), COUNTING).await;
        interceptor.sync_granted(vec![], &grant).await.unwrap();
        assert_eq!(stored(folder.path()), r#"{"seen":0}"#);
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_saves_before_the_one_that_replaces_it_starts() {
    let folder = tempfile::tempdir().unwrap();
    let interceptor = running(folder.path(), COUNTING).await;
    let grant = granted(&[Permission::Storage]);
    // The same again is not a change.
    let same = vec![(plugin(folder.path(), COUNTING), set("a"))];
    interceptor.sync_granted(same, &grant).await.unwrap();
    assert_eq!(stored(folder.path()), r#"{"seen":0}"#);

    let other = vec![(plugin(folder.path(), COUNTING), set("b"))];
    interceptor.sync_granted(other, &grant).await.unwrap();
    assert_eq!(stored(folder.path()), r#"{"seen":1,"stops":1}"#);
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_stays_after_being_told_is_started_over() {
    let source = r#"export default (dx) => {
        dx.on("stop", () => dx.storage.set("told", true));
        dx.setTimeout(() => dx.storage.set("runs", (dx.storage.get("runs") ?? 0) + 1), 1000);
    };"#;
    let folder = tempfile::tempdir().unwrap();
    let interceptor = running(folder.path(), source).await;
    let broken = r#"export default () => { throw new Error("broken"); };"#;
    let wanted = vec![(plugin(folder.path(), broken), set("a"))];
    interceptor
        .sync_granted(wanted, &granted(&[Permission::Storage]))
        .await
        .unwrap();
    assert_eq!(interceptor.plugin_names(), ["demo"]);
    assert_eq!(stored(folder.path()), r#"{"told":true}"#);

    // The old one begins again, and its timer with it.
    for _ in 0..3 {
        advance(SECOND).await;
        interceptor.run_due_timers().await;
    }
    assert_eq!(stored(folder.path()), r#"{"runs":1,"told":true}"#);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_takes_nothing_after_its_stop_whatever_the_handler_does() {
    for body in ["", "for (;;) {}", r#"throw new Error("no");"#] {
        let source = format!(
            r#"export default (dx) => {{
                dx.on("messageSend", () => {{}});
                dx.on("messageCreate", () => {{}});
                dx.setInterval(() => {{}}, 1000);
                dx.on("stop", () => {{ {body} }});
            }};"#
        );
        let mut plugin = start(r#""outgoing", "messages.read""#, &source)
            .await
            .unwrap();
        assert!(plugin.wants_stop());
        assert_eq!(
            plugin.stop().await.is_err(),
            body == "for (;;) {}",
            "{body}"
        );
        assert!(!plugin.wants_stop());
        assert!(!plugin.takes_message_send());
        assert!(!plugin.has_export(GATEWAY_MESSAGE_EXPORT));
        assert_eq!(plugin.next_timer(), None);
    }
}

#[test]
fn what_is_granted_is_told_apart_from_what_is_switched_on() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("plugins").join("demo");
    std::fs::create_dir_all(&dir).unwrap();
    let toml = "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n\
                permissions = [\"storage\"]\n[reasons]\nstorage = \"s\"\n";
    std::fs::write(dir.join("dexcord-plugin.toml"), toml).unwrap();
    std::fs::write(dir.join("main.js"), "export default () => {};").unwrap();

    let loader = open_plugin_loader(data.path()).unwrap();
    assert!(granted_permissions(&loader).is_empty());
    loader.accept(&loader.get("demo").unwrap(), &[]).unwrap();
    loader.disable("demo").unwrap();
    assert_eq!(
        granted_permissions(&loader),
        granted(&[Permission::Storage])
    );
    loader.revoke("demo").unwrap();
    assert!(granted_permissions(&loader).is_empty());
}
