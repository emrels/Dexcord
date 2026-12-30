//! The user's order of plugins: who is asked first, and whose word stands.

use crate::script_plugins::{manifest, marked};
use dexcli::{enabled_plugins, open_plugin_loader, plugin_stamp};
use dexcore::scene::{PluginScene, Scene, Target};
use dexnative::ui::panels::Panels;
use dexplugin::grant::{Grant, Grants};
use dexplugin::manifest::LoadedPlugin;
use dexplugin::runtime::without_kept;
use dexproxy::{
    GatewayDirection, GatewayMessage, InterceptAction, PluginProxyInterceptor, ProxyInterceptor,
};
use std::path::Path;
use tempfile::{tempdir, TempDir};
use tokio_tungstenite::tungstenite::Message;

/// Put a plugin called `name` under `data_dir`, not yet accepted.
fn write(data_dir: &Path, name: &str) {
    let dir = data_dir.join("plugins").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let toml = format!(
        "name = \"{name}\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n"
    );
    std::fs::write(dir.join("dexcord-plugin.toml"), toml).unwrap();
    std::fs::write(dir.join("main.js"), "export default () => {};").unwrap();
}

fn accept(data_dir: &Path, name: &str) {
    let loader = open_plugin_loader(data_dir).unwrap();
    let manifest = loader.get(name).unwrap();
    loader.accept(&manifest, &[]).unwrap();
}

/// The plugins that are to run, first to last.
fn running(data_dir: &Path) -> Vec<String> {
    let loader = open_plugin_loader(data_dir).unwrap();
    (enabled_plugins(&loader).into_iter())
        .map(|plugin| plugin.manifest.name)
        .collect()
}

fn installed(names: &[&str]) -> TempDir {
    let data = tempdir().unwrap();
    for name in names {
        write(data.path(), name);
    }
    data
}

fn put_first(data_dir: &Path, names: &[&str]) -> dexcore::DexResult<()> {
    let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    open_plugin_loader(data_dir).unwrap().put_first(&names)
}

#[test]
fn a_plugin_goes_after_those_accepted_before_it_whatever_its_name() {
    let data = installed(&["b", "c", "a"]);
    accept(data.path(), "c");
    accept(data.path(), "b");
    accept(data.path(), "a");
    assert_eq!(running(data.path()), ["c", "b", "a"]);

    // Taking it back and accepting it again leaves its place.
    open_plugin_loader(data.path())
        .unwrap()
        .revoke("c")
        .unwrap();
    accept(data.path(), "c");
    assert_eq!(running(data.path()), ["c", "b", "a"]);

    // Another of a removed one's name starts at the end.
    assert!(dexcli::uninstall_plugin(data.path(), "c").unwrap());
    write(data.path(), "c");
    accept(data.path(), "c");
    assert_eq!(running(data.path()), ["b", "a", "c"]);
}

#[test]
fn the_user_puts_plugins_ahead_of_the_rest() {
    let data = installed(&["a", "b", "c", "new"]);
    for name in ["a", "b", "c"] {
        accept(data.path(), name);
    }
    let before = plugin_stamp(data.path());
    put_first(data.path(), &["c", "a"]).unwrap();
    assert_eq!(running(data.path()), ["c", "a", "b"]);
    // A running proxy sees the change.
    assert_ne!(plugin_stamp(data.path()), before);

    for wrong in [&["b", "nobody"][..], &["b", "b"]] {
        assert!(put_first(data.path(), wrong).is_err(), "{wrong:?}");
    }
    assert_eq!(running(data.path()), ["c", "a", "b"]);

    // Ordering others gave the one not accepted yet no place.
    accept(data.path(), "new");
    assert_eq!(running(data.path()), ["c", "a", "b", "new"]);
}

#[test]
fn those_accepted_before_there_was_an_order_go_by_name() {
    let data = installed(&["zed", "abc", "mid"]);
    let grants = Grants::new(&data.path().join("plugins"));
    grants.set("zed", Some(Grant::default())).unwrap();
    grants.set("abc", Some(Grant::default())).unwrap();
    assert_eq!(running(data.path()), ["abc", "zed"]);
    accept(data.path(), "mid");
    assert_eq!(running(data.path()), ["abc", "zed", "mid"]);

    // Accepting one of them again, also after taking it back, leaves it there.
    accept(data.path(), "abc");
    assert_eq!(running(data.path()), ["abc", "zed", "mid"]);
    std::fs::remove_file(data.path().join("plugins").join("plugin-order.json")).unwrap();
    accept(data.path(), "abc");
    assert_eq!(running(data.path()), ["abc", "mid", "zed"]);
    std::fs::remove_file(data.path().join("plugins").join("plugin-order.json")).unwrap();
    open_plugin_loader(data.path())
        .unwrap()
        .revoke("abc")
        .unwrap();
    accept(data.path(), "abc");
    assert_eq!(running(data.path()), ["abc", "mid", "zed"]);

    // A file of the order that cannot be read orders by name.
    std::fs::write(data.path().join("plugins").join("plugin-order.json"), "{").unwrap();
    assert_eq!(running(data.path()), ["abc", "mid", "zed"]);
}

#[test]
fn one_that_cannot_be_loaded_keeps_its_place() {
    let data = installed(&["a", "b", "c"]);
    for name in ["a", "b", "c"] {
        accept(data.path(), name);
    }
    let manifest = data
        .path()
        .join("plugins")
        .join("a")
        .join("dexcord-plugin.toml");
    let written = std::fs::read(&manifest).unwrap();
    std::fs::write(&manifest, "not a manifest").unwrap();
    put_first(data.path(), &["c"]).unwrap();
    std::fs::write(&manifest, written).unwrap();
    assert_eq!(running(data.path()), ["c", "a", "b"]);
}

#[test]
fn only_what_is_kept_is_taken_out_of_a_frame() {
    let one = r#"{"t":"MESSAGE_DELETE","d":{"id":"7"}}"#;
    let many = r#"{"t":"MESSAGE_DELETE_BULK","d":{"ids":["7","8"]}}"#;
    let kept = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();

    for frame in [one, many] {
        assert_eq!(without_kept(frame, &[]), frame);
        assert_eq!(without_kept(frame, &kept(&["9"])), frame);
    }
    assert_eq!(without_kept(one, &kept(&["7"])), "");
    assert_eq!(without_kept(many, &kept(&["7", "8", "7"])), "");
    let rest = without_kept(many, &kept(&["7"]));
    assert!(rest.contains("\"8\"") && !rest.contains("\"7\""), "{rest}");
}

#[test]
fn where_panels_overlap_the_first_plugin_is_on_top() {
    let json = r#"{"panels":[{"id":"a","width":100,"height":100,
        "items":[{"type":"button","id":"go","x":0,"y":0,"width":100,"height":100,"label":"go"}]}]}"#;
    let scene = |plugin: &str| PluginScene {
        plugin: plugin.to_string(),
        panels: Scene::parse(json).unwrap().panels,
        styles: Vec::new(),
        slots: Vec::new(),
        menu: None,
    };
    let mut panels = Panels::default();
    panels.set_viewport(1000.0, 800.0);
    let scenes = vec![scene("zed"), scene("abc")];
    panels.set_scenes(scenes.clone());
    let at = panels.bounds(&scenes[0].panels[0]);
    let press = panels.click(at.x + 5.0, at.y + 5.0).unwrap();
    assert_eq!(press.plugin, "zed");
    // The same scenes again are no change.
    assert!(!panels.set_scenes(scenes));
}

/// A script plugin called `name` that reads messages and marks what it is told
/// is deleted, keeping those in `keeps`.
fn script(name: &str, keeps: &str) -> (LoadedPlugin, std::collections::HashMap<String, String>) {
    let mut manifest = manifest(r#""messages", "appearance""#, "").unwrap();
    manifest.name = name.to_string();
    let source = format!(
        r##"export default (dx) => {{
            dx.on("messageDelete", (event) => {{
                if ([{keeps}].includes(event.id)) event.keep();
                dx.style({{ message: event.id }}, {{ background: "#5c1a1a" }});
            }});
        }};"##
    );
    let plugin = LoadedPlugin {
        manifest,
        path: std::env::temp_dir(),
        code: source.into_bytes(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    (plugin, Default::default())
}

/// What the client is told of a frame from the server; `None` for nothing.
async fn told(interceptor: &PluginProxyInterceptor, frame: &str) -> Option<String> {
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: Message::Text(frame.to_string()),
        })
        .await;
    match action {
        InterceptAction::Modify(Message::Text(text)) => Some(text),
        InterceptAction::Suppress => None,
        _ => panic!("not an action on a text frame"),
    }
}

/// The messages each running plugin marked, plugins in their order.
async fn marks(interceptor: &PluginProxyInterceptor) -> Vec<(String, Vec<Target>)> {
    let scenes = interceptor.scenes().await;
    (scenes.into_iter())
        .map(|scene| {
            let targets = scene.styles.into_iter().map(|rule| rule.target).collect();
            (scene.plugin, targets)
        })
        .collect()
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_hears_of_a_deletion_that_one_before_it_keeps() {
    let interceptor =
        PluginProxyInterceptor::from_plugins(vec![script("one", "\"8\""), script("two", "\"9\"")])
            .await
            .unwrap();
    let bulk = r#"{"op":0,"s":3,"t":"MESSAGE_DELETE_BULK","d":{"ids":["7","8","9"]}}"#;
    let rest = told(&interceptor, bulk).await.unwrap();
    assert!(
        rest.contains("\"7\"") && !rest.contains("\"8\"") && !rest.contains("\"9\""),
        "{rest}"
    );
    let all = ["7", "8", "9"].map(|id| Target::Message(id.to_string()));
    let marked = marks(&interceptor).await;
    assert_eq!(marked[0], ("one".to_string(), all.to_vec()));
    assert_eq!(marked[1], ("two".to_string(), all.to_vec()));

    let single = r#"{"op":0,"s":4,"t":"MESSAGE_DELETE","d":{"id":"8","channel_id":"1"}}"#;
    assert_eq!(told(&interceptor, single).await, None);

    // Put the other way round while they run.
    interceptor
        .sync(vec![script("two", "\"9\""), script("one", "\"8\"")])
        .await
        .unwrap();
    assert_eq!(interceptor.plugin_names(), ["two", "one"]);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_alone_still_keeps_and_marks_as_before() {
    let (plugin, _) = script("demo", "\"7\"");
    let mut instance = dexplugin::runtime::PluginRuntime::new()
        .unwrap()
        .instantiate(&plugin)
        .await
        .unwrap();
    let frame = r#"{"op":0,"s":2,"t":"MESSAGE_DELETE","d":{"id":"7","channel_id":"1"}}"#;
    assert_eq!(instance.kept_of("s2c", frame).await.unwrap(), ["7"]);
    assert_eq!(marked(&instance), [Target::Message("7".to_string())]);
}
