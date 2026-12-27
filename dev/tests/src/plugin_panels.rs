//! Plugin drawing: what a scene may hold, where panels sit, and the pipe
//! between the proxy and Discord.

use dexcore::scene::{rgba, PluginScene, Scene, Target, UiEvent, UiReply, UiRequest};
use dexnative::ui::panels::Panels;
use dexnative::ui::text::TextPainter;
use dexplugin::manifest::{LoadedPlugin, PluginManifest};
use dexplugin::runtime::PluginRuntime;
use dexproxy::{serve_ui, PluginProxyInterceptor};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::Arc;

fn scene(json: &str) -> Panels {
    let mut panels = Panels::default();
    panels.set_viewport(1000.0, 800.0);
    panels.set_scenes(vec![PluginScene {
        plugin: "demo".to_string(),
        panels: Scene::parse(json).unwrap().panels,
        styles: Vec::new(),
    }]);
    panels
}

#[test]
fn a_scene_that_cannot_be_drawn_is_refused() {
    for json in [
        "not json",
        r#"{"panels":[{"id":"a","width":1,"height":1,"items":[{"type":"div"}]}]}"#,
        r#"{"panels":[{"id":"a","width":100000,"height":1}]}"#,
        r##"{"panels":[{"id":"a","width":1,"height":1,"color":"#12"}]}"##,
    ] {
        assert!(Scene::parse(json).is_err(), "{json}");
    }
    let many = vec![r#"{"id":"a","width":1,"height":1}"#; 9].join(",");
    assert!(Scene::parse(&format!(r#"{{"panels":[{many}]}}"#)).is_err());
    assert_eq!(rgba("#ff000080").unwrap()[0], 1.0);
    assert!(rgba("ff0000").is_none());
}

#[test]
fn a_press_lands_on_the_button_under_it() {
    let panels = scene(
        r#"{"panels":[{"id":"p","anchor":"bottom-right","x":10,"y":10,
            "width":100,"height":40,"items":[
            {"type":"button","id":"go","x":10,"y":5,"width":50,"height":30,"label":"Go"}]}]}"#,
    );
    // The panel spans 890..990 by 750..790.
    let press = panels.click(910.0, 760.0).unwrap();
    assert_eq!(
        (press.plugin.as_str(), press.button.as_str()),
        ("demo", "go")
    );
    assert!(panels.captures(895.0, 752.0));
    assert!(panels.click(895.0, 752.0).is_none());
    assert!(!panels.captures(880.0, 760.0));
}

#[test]
fn a_large_panel_names_its_plugin_and_stays_below_the_title_bar() {
    let json = r#"{"panels":[{"id":"big","x":-500,"y":0,"width":300,"height":200}]}"#;
    let panels = scene(json);
    let panel = &Scene::parse(json).unwrap().panels[0];
    let bounds = panels.bounds(panel);
    assert_eq!((bounds.x, bounds.y, bounds.h), (0.0, 34.0, 218.0));

    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf").unwrap();
    let mut text = TextPainter::new(&font).unwrap();
    let mut quads = Vec::new();
    panels.paint(&mut text, &mut quads);
    // More than the background: the plugin's name.
    assert!(quads.len() > 1);
}

/// Send one request line and read the reply.
fn exchange(pipe: &mut BufReader<std::fs::File>, events: Vec<UiEvent>) -> UiReply {
    let mut line = serde_json::to_string(&UiRequest { events }).unwrap();
    line.push('\n');
    pipe.get_mut().write_all(line.as_bytes()).unwrap();
    line.clear();
    pipe.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn connect(name: &str) -> BufReader<std::fs::File> {
    for _ in 0..100 {
        let options = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(name);
        if let Ok(pipe) = options {
            return BufReader::new(pipe);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("no pipe server");
}

fn pipe_name(test: &str) -> String {
    format!(r"\\.\pipe\dexcord-test-{test}-{}", std::process::id())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pipe_answers_one_client_after_another() {
    let name = pipe_name("empty");
    let server = tokio::spawn(serve_ui(
        name.clone(),
        Arc::new(PluginProxyInterceptor::new()),
    ));
    tokio::task::spawn_blocking(move || {
        for _ in 0..2 {
            assert!(exchange(&mut connect(&name), Vec::new()).scenes.is_empty());
        }
    })
    .await
    .unwrap();
    server.abort();
}

/// Needs the built component:
/// `DEXCORD_PANEL_WASM=<path> cargo test -- --ignored panel_plugin`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs DEXCORD_PANEL_WASM"]
async fn panel_plugin_opens_its_window_through_the_pipe() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dexcord-panel");
    let plugin = LoadedPlugin {
        manifest: PluginManifest::load_from_dir(&dir).unwrap(),
        path: dir,
        wasm_bytes: std::fs::read(std::env::var("DEXCORD_PANEL_WASM").unwrap()).unwrap(),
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
    let name = pipe_name("panel");
    let server = tokio::spawn(serve_ui(name.clone(), Arc::new(interceptor)));

    tokio::task::spawn_blocking(move || {
        let mut pipe = connect(&name);
        let closed = exchange(&mut pipe, Vec::new()).scenes;
        assert_eq!(closed[0].panels.len(), 1);

        let mut panels = Panels::default();
        panels.set_viewport(1280.0, 800.0);
        panels.set_scenes(closed.clone());
        let button = panels.bounds(&closed[0].panels[0]);
        let press = panels.click(button.x + 5.0, button.y + 5.0).unwrap();

        exchange(&mut pipe, vec![press]);
        let opened = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            exchange(&mut pipe, Vec::new()).scenes[0].panels.len() == 2
        });
        assert!(opened, "the window did not open");
    })
    .await
    .unwrap();
    server.abort();
}

#[test]
fn a_hostile_scene_is_drawn_within_bounds() {
    let line = "W".repeat(200);
    let text = format!(r#"{{"type":"text","x":-8000,"y":0,"size":48,"text":"{line}"}}"#);
    let items = vec![text; 256].join(",");
    let json = format!(
        r##"{{"panels":[{{"id":"a","width":8000,"height":8000,"color":"#00000000",
            "items":[{items}]}}]}}"##
    );
    let panels = scene(&json);
    let bounds = panels.bounds(&Scene::parse(&json).unwrap().panels[0]);
    // Never the whole window, and never unseen.
    assert!(bounds.w <= 750.0 && bounds.h <= 618.0);

    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf").unwrap();
    let mut painter = TextPainter::new(&font).unwrap();
    let mut quads = Vec::new();
    panels.paint(&mut painter, &mut quads);
    assert!(quads[0].background.a >= 0.9);
    // One text run past the budget at most.
    assert!(quads.len() < 40_000, "{}", quads.len());
}

/// Needs the built component:
/// `DEXCORD_KEEP_DELETED_WASM=<path> cargo test -- --ignored keep_deleted`
#[tokio::test]
#[ignore = "needs DEXCORD_KEEP_DELETED_WASM"]
async fn keep_deleted_drops_the_deletion_and_marks_the_message() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dexcord-keep-deleted");
    let plugin = LoadedPlugin {
        manifest: PluginManifest::load_from_dir(&dir).unwrap(),
        path: dir,
        wasm_bytes: std::fs::read(std::env::var("DEXCORD_KEEP_DELETED_WASM").unwrap()).unwrap(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let mut instance = PluginRuntime::new()
        .unwrap()
        .instantiate(&plugin)
        .await
        .unwrap();
    let scene = instance.scene();

    let other = r#"{"op":0,"s":1,"t":"MESSAGE_CREATE","d":{"id":"7","content":"MESSAGE_DELETE"}}"#;
    assert_eq!(
        instance.on_gateway_message("s2c", other).await.unwrap(),
        other
    );
    assert!(scene.get().styles.is_empty());

    for deletion in [
        r#"{"op":0,"s":2,"t":"MESSAGE_DELETE","d":{"id":"7","channel_id":"1"}}"#,
        r#"{"op":0,"s":3,"t":"MESSAGE_DELETE_BULK","d":{"ids":["8","7"],"channel_id":"1"}}"#,
    ] {
        assert_eq!(
            instance.on_gateway_message("s2c", deletion).await.unwrap(),
            ""
        );
    }
    let marked: Vec<Target> = scene
        .get()
        .styles
        .into_iter()
        .map(|rule| rule.target)
        .collect();
    assert_eq!(
        marked,
        [
            Target::Message("7".to_string()),
            Target::Message("8".to_string())
        ]
    );
}
