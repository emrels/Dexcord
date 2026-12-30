//! What a script plugin is told as it is stopped, and when. The tests that run
//! one need the built engine (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::script_plugins::{manifest, start};
use dexcli::{granted_permissions, open_plugin_loader};
use dexplugin::capability::Permission;
use dexplugin::manifest::LoadedPlugin;
use dexplugin::runtime::GATEWAY_MESSAGE_EXPORT;
use dexproxy::intercept::{ProxyInterceptor, RestRequest, RestRequestAction};
use dexproxy::PluginProxyInterceptor;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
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
        modules: Default::default(),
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

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_stays_after_being_told_is_started_over_at_once() {
    let source = r#"export default (dx) => {
        const count = (what) => dx.storage.set(what, (dx.storage.get(what) ?? 0) + 1);
        count("loads");
        dx.on("stop", () => count("told"));
    };"#;
    let folder = tempfile::tempdir().unwrap();
    let interceptor = running(folder.path(), source).await;
    let grant = granted(&[Permission::Storage]);
    let broken = r#"export default () => { throw new Error("broken"); };"#;
    // The second time, the same update is not tried and nothing is told again.
    for _ in 0..2 {
        let wanted = vec![(plugin(folder.path(), broken), set("a"))];
        interceptor.sync_granted(wanted, &grant).await.unwrap();
        assert_eq!(interceptor.plugin_names(), ["demo"]);
        assert_eq!(stored(folder.path()), r#"{"loads":2,"told":1}"#);
    }
    // Another update is.
    let wanted = vec![(plugin(folder.path(), source), set("b"))];
    interceptor.sync_granted(wanted, &grant).await.unwrap();
    assert_eq!(stored(folder.path()), r#"{"loads":3,"told":2}"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_sees_every_message_while_it_is_replaced() {
    // Slow to start, so that messages arrive meanwhile.
    let version = |tag: &str| {
        let source = format!(
            r#"export default (dx) => {{
                for (let n = 0; n < 3_000_000; n++);
                dx.on("messageSend", (draft) => {{ draft.content = "{tag}"; }});
                dx.on("stop", () => {{}});
            }};"#
        );
        let mut plugin = plugin(Path::new("."), &source);
        plugin.manifest = manifest(r#""outgoing""#, "").unwrap();
        vec![(plugin, set("a"))]
    };
    let interceptor = Arc::new(PluginProxyInterceptor::new());
    interceptor.sync(version("old")).await.unwrap();

    let swapping = interceptor.clone();
    let (wanted, grant) = (version("new"), granted(&[Permission::Outgoing]));
    let swap = tokio::spawn(async move { swapping.sync_granted(wanted, &grant).await });
    let mut swapped = false;
    while !swapped {
        swapped = swap.is_finished();
        let sent = content_sent(&interceptor).await;
        assert!(sent == "old" || sent == "new", "went out as {sent}");
    }
    swap.await.unwrap().unwrap();
    assert_eq!(content_sent(&interceptor).await, "new");
}

/// What a message written as `hi` goes out as.
async fn content_sent(interceptor: &PluginProxyInterceptor) -> String {
    let request = RestRequest {
        method: "POST".into(),
        uri: "/api/v9/channels/7/messages".into(),
        host: "discord.com".into(),
        headers: http::HeaderMap::new(),
        body: br#"{"content":"hi"}"#.to_vec(),
    };
    let RestRequestAction::Modify(request) = interceptor.on_rest_request(request).await else {
        return "hi".to_string();
    };
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    body["content"].as_str().unwrap().to_string()
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_is_not_told_when_the_one_that_replaces_it_holds_less() {
    let folder = tempfile::tempdir().unwrap();
    let mut before = plugin(folder.path(), COUNTING);
    before.manifest = manifest(r#""storage", "appearance""#, "").unwrap();
    let interceptor = PluginProxyInterceptor::new().with_storage_on_disk();
    interceptor.sync(vec![(before, set("a"))]).await.unwrap();

    let after = vec![(plugin(folder.path(), COUNTING), set("a"))];
    let grant = granted(&[Permission::Storage]);
    interceptor.sync_granted(after, &grant).await.unwrap();
    assert_eq!(stored(folder.path()), r#"{"seen":0}"#);
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_failed_is_not_told() {
    let source = r#"export default (dx) => {
        dx.on("stop", () => dx.storage.set("told", true));
        dx.setTimeout(() => { for (;;) {} }, 1000);
    };"#;
    let folder = tempfile::tempdir().unwrap();
    let interceptor = running(folder.path(), source).await;
    advance(SECOND).await;
    interceptor.run_due_timers().await;
    let grant = granted(&[Permission::Storage]);
    interceptor.sync_granted(vec![], &grant).await.unwrap();
    assert!(!folder.path().join("storage.json").exists());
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

    // Nor has one that is gone any.
    loader.accept(&loader.get("demo").unwrap(), &[]).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(granted_permissions(&open_plugin_loader(data.path()).unwrap()).is_empty());
}
