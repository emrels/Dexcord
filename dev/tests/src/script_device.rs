//! What a press of a plugin's button may have done on the computer. Nothing
//! here touches the clipboard or opens anything: a recorder stands in.

use crate::script_plugins::manifest;
use dexcore::scene::{SlotItem, UiEvent};
use dexplugin::permission::{warnings, Permission};
use dexplugin::runtime::{Device, DeviceAction, PluginInstance, PluginRuntime, RuntimeOptions};
use dexplugin::LoadedPlugin;
use dexproxy::PluginProxyInterceptor;
use std::sync::{Arc, Mutex};

const ALL: &str = r#""interface", "device.clipboard", "device.open", "device.save""#;

#[derive(Debug, Default)]
struct Recorder {
    done: Mutex<Vec<DeviceAction>>,
    broken: bool,
}

impl Recorder {
    fn done(&self) -> Vec<DeviceAction> {
        self.done.lock().unwrap().clone()
    }
}

impl Device for Recorder {
    fn perform(&self, plugin: &str, action: &DeviceAction) -> Result<(), String> {
        assert_eq!(plugin, "demo");
        if self.broken {
            return Err("it broke".to_string());
        }
        self.done.lock().unwrap().push(action.clone());
        Ok(())
    }
}

fn plugin(permissions: &str, code: &str) -> LoadedPlugin {
    LoadedPlugin {
        manifest: manifest(permissions, "").unwrap(),
        path: std::env::temp_dir(),
        code: code.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    }
}

/// A plugin with one button, whose press runs `run`. What it throws is the
/// slot's text.
fn button(before: &str, run: &str) -> String {
    format!(
        r#"export default (dx) => {{
            {before}
            let said = "";
            const handle = dx.ui.slot("titleBar", () => ({{
                type: "row",
                children: [
                    {{ type: "button", label: "Go", onPress: async () => {{
                        try {{ {run} }} catch (error) {{ said = String(error.message); }}
                        handle.update();
                    }} }},
                    {{ type: "text", text: said.slice(0, 32) }},
                ],
            }}));
        }};"#
    )
}

async fn start(permissions: &str, code: &str, device: Arc<Recorder>) -> PluginInstance {
    let runtime = PluginRuntime::with_options(RuntimeOptions {
        device,
        ..RuntimeOptions::default()
    })
    .unwrap();
    let plugin = plugin(permissions, code);
    runtime.instantiate(&plugin).await.unwrap()
}

fn items(plugin: &PluginInstance) -> Vec<SlotItem> {
    plugin.scene().get().slots.remove(0).items
}

fn button_id(item: &SlotItem) -> u64 {
    match item {
        SlotItem::Button { id, .. } => *id,
        other => panic!("not a button: {other:?}"),
    }
}

/// Press the button, and give what the slot says after it.
async fn press(plugin: &mut PluginInstance) -> String {
    let id = button_id(&items(plugin)[0]);
    let event = format!(r#"{{"panel":"titleBar","button":"{id}"}}"#);
    plugin.on_ui_event(&event).await.unwrap();
    match items(plugin).get(1) {
        Some(SlotItem::Text { text }) => text.clone(),
        _ => String::new(),
    }
}

fn copied(text: &str) -> DeviceAction {
    DeviceAction::Copy(text.to_string())
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_device_does_one_thing_for_a_press() {
    let device = Arc::new(Recorder::default());
    let run = r#"await null;
        dx.device.copy("one");
        dx.device.copy("two");"#;
    let mut plugin = start(ALL, &button("", run), device.clone()).await;

    assert!(press(&mut plugin).await.starts_with("this needs a press"));
    assert_eq!(device.done(), [copied("one")]);
    press(&mut plugin).await;
    assert_eq!(device.done(), [copied("one"), copied("one")]);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_device_does_nothing_without_a_press() {
    let device = Arc::new(Recorder::default());
    let before = r#"try { dx.device.copy("at start"); } catch {}
        dx.setTimeout(() => dx.device.copy("later"), 1000);"#;
    // A press that does nothing leaves nothing over for the timer it sets.
    let run = r#"dx.setTimeout(() => dx.device.copy("after the press"), 1000);"#;
    let mut plugin = start(ALL, &button(before, run), device.clone()).await;
    press(&mut plugin).await;
    while let Some(due) = plugin.next_timer() {
        tokio::time::sleep_until(due.into()).await;
        plugin.on_timers().await.unwrap();
    }
    assert_eq!(device.done(), []);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_device_still_hears_the_press_that_starts_it_over() {
    let code = r#"export default (dx) => {
        dx.ui.slot("titleBar", () => ({
            type: "row",
            children: [
                { type: "button", label: "Go", onPress: () => dx.device.copy("again") },
                { type: "button", label: "Hang", onPress: () => { for (;;); } },
            ],
        }));
    };"#;
    let device = Arc::new(Recorder::default());
    let mut plugin = start(ALL, code, device.clone()).await;

    let hang = button_id(&items(&plugin)[1]);
    let event = format!(r#"{{"panel":"titleBar","button":"{hang}"}}"#);
    assert!(plugin.on_ui_event(&event).await.is_err());
    press(&mut plugin).await;
    assert_eq!(device.done(), [copied("again")]);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_device_needs_its_own_permission() {
    let device = Arc::new(Recorder::default());
    let code = button("", r#"dx.device.openLink("https://example.com");"#);
    let permissions = r#""interface", "device.clipboard""#;
    let mut plugin = start(permissions, &code, device.clone()).await;
    assert!(press(&mut plugin)
        .await
        .starts_with("this needs the permission"));
    assert_eq!(device.done(), []);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_device_opens_and_saves_only_what_is_safe() {
    let good_links = [
        "https://example.com/a?b=c%20d#e",
        "http://example.com",
        "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "steam://openurl/https://store.steampowered.com/app/1",
    ];
    let bad_links = [
        "file:///c:/windows/system32/calc.exe",
        "javascript:alert(1)",
        "ms-msdt:/id",
        "https://",
        "https://a b",
        "https://x/\"--flag",
        "https://discord.com@evil.example",
        "spotify:app:x",
        "spotify:track:../x",
        "steam://run/440",
        "steam://openurl/file:///c:/x",
    ];
    let good_names = ["notes (2).txt", "Ünal.md", "data.JSON", "a.b.txt", "x.log"];
    let bad_names = [
        "run.bat",
        "link.lnk",
        "page.html",
        "sheet.csv",
        "plain",
        ".txt",
        "a.txt.",
        " a.txt",
        "..\\a.txt",
        "a/b.txt",
        "c:a.txt",
        "CON.txt",
        "com1.log",
        "nul .txt",
    ];
    // Each press tries the next one.
    let run = r#"const next = at++;
        if (next < links.length) dx.device.openLink(links[next]);
        else dx.device.saveFile(names[next - links.length], "text");"#;
    let links = serde_json::json!([&good_links[..], &bad_links[..]].concat());
    let names = serde_json::json!([&good_names[..], &bad_names[..]].concat());
    let before = format!("const links = {links}; const names = {names}; let at = 0;");
    let device = Arc::new(Recorder::default());
    let mut plugin = start(ALL, &button(&before, run), device.clone()).await;
    for _ in 0..good_links.len() + bad_links.len() + good_names.len() + bad_names.len() {
        press(&mut plugin).await;
    }

    let opened = good_links.map(|link| DeviceAction::Open(link.to_string()));
    let saved = good_names.map(|name| DeviceAction::Save {
        name: name.to_string(),
        text: "text".to_string(),
    });
    assert_eq!(device.done(), [&opened[..], &saved[..]].concat());
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_device_is_told_why_it_was_not_done() {
    let device = Arc::new(Recorder {
        broken: true,
        ..Recorder::default()
    });
    let code = button("", r#"dx.device.copy("x");"#);
    let mut plugin = start(ALL, &code, device).await;
    assert_eq!(press(&mut plugin).await, "it broke");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_device_is_reached_through_the_proxy() {
    let device = Arc::new(Recorder::default());
    let running = PluginProxyInterceptor::new().with_device(device.clone());
    let code = button("", r#"dx.device.copy("through");"#);
    let wanted = vec![(plugin(ALL, &code), Default::default())];
    running.sync(wanted).await.unwrap();

    let scene = running.scenes().await.remove(0);
    let event = UiEvent {
        plugin: "demo".to_string(),
        panel: "titleBar".to_string(),
        button: button_id(&scene.slots[0].items[0]).to_string(),
    };
    running.ui_event(&event).await;
    assert_eq!(device.done(), [copied("through")]);
}

#[test]
fn a_chosen_name_of_another_kind_gets_the_plugins_ending() {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, text| dexcli::write_chosen(&folder.path().join(name), "txt", text);
    let read = |name: &str| std::fs::read_to_string(folder.path().join(name)).unwrap();

    // The window has asked before a file of a saved kind is replaced.
    write("a.md", "first").unwrap();
    write("a.md", "second").unwrap();
    assert_eq!(read("a.md"), "second");

    write("run.bat", "text").unwrap();
    assert_eq!(read("run.bat.txt"), "text");
    assert!(!folder.path().join("run.bat").exists());
    // It did not ask about this one.
    assert!(write("run.bat", "other").is_err());
    assert_eq!(read("run.bat.txt"), "text");
}

#[test]
fn opening_links_with_something_private_to_tell_is_warned_of() {
    let warned = |held: &[Permission]| {
        warnings(held)
            .iter()
            .any(|warning| warning.contains("website"))
    };
    assert!(warned(&[Permission::MessagesRead, Permission::DeviceOpen]));
    assert!(warned(&[Permission::Directory, Permission::DeviceOpen]));
    assert!(!warned(&[Permission::Interface, Permission::DeviceOpen]));
}
