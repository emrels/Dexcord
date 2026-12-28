//! Script plugins: what their manifest may say, and, with the built engine
//! (`dev/build-js.ps1`), what they are given and may do:
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use dexcore::scene::Target;
use dexcore::scene::{Popup, PopupNode, SlotItem};
use dexplugin::capability::Capability;
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{resolve_code_path, LoadedPlugin, PluginManifest};
use dexplugin::runtime::{PluginInstance, PluginRuntime, GATEWAY_MESSAGE_EXPORT};

fn manifest(permissions: &str, rest: &str) -> dexcore::DexResult<PluginManifest> {
    let dir = tempfile::tempdir().unwrap();
    let toml = format!(
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\n\
         main = \"main.js\"\npermissions = [{permissions}]\n{rest}"
    );
    std::fs::write(dir.path().join("dexcord-plugin.toml"), toml).unwrap();
    PluginManifest::load_from_dir(dir.path())
}

#[test]
fn permissions_become_the_capabilities_they_need() {
    let manifest = manifest(r#""messages", "appearance""#, "").unwrap();
    assert_eq!(manifest.capabilities, [Capability::Gateway, Capability::Ui]);
}

#[test]
fn a_script_manifest_cannot_ask_for_more() {
    for (permissions, rest) in [
        (r#""network""#, ""),
        (r#""native""#, ""),
        ("", r#"capabilities = ["gateway"]"#),
    ] {
        assert!(manifest(permissions, rest).is_err(), "{permissions}{rest}");
    }
    for main in ["../main.js", "sub/main.js", r"C:\main.js", "main.ts"] {
        let dir = tempfile::tempdir().unwrap();
        let toml =
            format!("name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = '{main}'\n");
        std::fs::write(dir.path().join("dexcord-plugin.toml"), toml).unwrap();
        assert!(PluginManifest::load_from_dir(dir.path()).is_err(), "{main}");
    }
}

async fn start(permissions: &str, source: &str) -> dexcore::DexResult<PluginInstance> {
    let plugin = LoadedPlugin {
        manifest: manifest(permissions, "").unwrap(),
        path: std::env::temp_dir(),
        code: source.as_bytes().to_vec(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    PluginRuntime::new().unwrap().instantiate(&plugin).await
}

const KEEP: &str = r##"export default (dx) => {
    dx.on("messageDelete", (event) => {
        event.keep();
        dx.style({ message: event.id }, { background: "#5c1a1a" });
    });
};"##;

fn delete(id: &str) -> String {
    format!(r#"{{"op":0,"s":2,"t":"MESSAGE_DELETE","d":{{"id":"{id}","channel_id":"1"}}}}"#)
}

fn marked(instance: &PluginInstance) -> Vec<Target> {
    let styles = instance.scene().get().styles;
    styles.into_iter().map(|rule| rule.target).collect()
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_keeps_a_deleted_message_and_marks_it() {
    let mut plugin = start(r#""messages", "appearance""#, KEEP).await.unwrap();
    assert!(plugin.has_export(GATEWAY_MESSAGE_EXPORT));

    assert_eq!(
        plugin
            .on_gateway_message("s2c", &delete("7"))
            .await
            .unwrap(),
        ""
    );
    let bulk = r#"{"op":0,"s":3,"t":"MESSAGE_DELETE_BULK","d":{"ids":["8","9"],"channel_id":"1"}}"#;
    assert_eq!(plugin.on_gateway_message("s2c", bulk).await.unwrap(), "");
    assert_eq!(
        marked(&plugin),
        ["7", "8", "9"].map(|id| Target::Message(id.to_string()))
    );
    // Frames that are not deletions, and our own, go on as they are.
    let other = r#"{"op":0,"s":4,"t":"TYPING_START","d":{"note":"MESSAGE_DELETE"}}"#;
    for (direction, frame) in [("s2c", other.to_string()), ("c2s", delete("10"))] {
        assert_eq!(
            plugin.on_gateway_message(direction, &frame).await.unwrap(),
            frame
        );
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_of_the_keep_deleted_plugin_keeps_and_marks() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dexcord-keep-deleted");
    let manifest = PluginManifest::load_from_dir(&dir).unwrap();
    manifest.validate().unwrap();
    let plugin = LoadedPlugin {
        code: std::fs::read(resolve_code_path(&dir, &manifest).unwrap()).unwrap(),
        manifest,
        path: dir,
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let mut plugin = PluginRuntime::new()
        .unwrap()
        .instantiate(&plugin)
        .await
        .unwrap();
    assert_eq!(
        plugin
            .on_gateway_message("s2c", &delete("7"))
            .await
            .unwrap(),
        ""
    );
    assert_eq!(marked(&plugin), [Target::Message("7".to_string())]);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_is_given_the_fields_of_a_message_and_cannot_change_the_frame() {
    // It keeps a later deletion only if the message before it read as expected.
    let source = r#"export default (dx) => {
        let seen = "";
        dx.on("messageCreate", (m) => {
            seen = [m.id, m.channelId, m.guildId, m.author.name, m.content, m.sentAt, Object.keys(m).length].join();
            m.content = "changed";
        });
        dx.on("messageUpdate", ({ message }) => { seen += "|" + message.content; });
        dx.on("messageDelete", (event) => {
            if (seen === "4194304,2,3,Ann,hi,1420070400001,6|bye") event.keep();
        });
    };"#;
    let mut plugin = start(r#""messages""#, source).await.unwrap();
    let create = r#"{"op":0,"s":1,"t":"MESSAGE_CREATE","d":{"id":"4194304","channel_id":"2","guild_id":"3","content":"hi","author":{"id":"4","username":"ann","global_name":"Ann"}}}"#;
    // A preview being added is not an edit.
    let preview = r#"{"op":0,"s":2,"t":"MESSAGE_UPDATE","d":{"id":"4194304","channel_id":"2","content":"no","edited_timestamp":null}}"#;
    let edit = r#"{"op":0,"s":3,"t":"MESSAGE_UPDATE","d":{"id":"4194304","channel_id":"2","content":"bye","edited_timestamp":"2026-01-01T00:00:00Z"}}"#;
    for frame in [create, preview, edit] {
        assert_eq!(
            plugin.on_gateway_message("s2c", frame).await.unwrap(),
            frame
        );
    }
    assert_eq!(
        plugin
            .on_gateway_message("s2c", &delete("1"))
            .await
            .unwrap(),
        ""
    );
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_only_does_what_its_permissions_allow() {
    let source = r#"export default (dx) => { dx.on("messageDelete", () => {}); };"#;
    let refused = start(r#""appearance""#, source).await.unwrap_err();
    assert!(refused.to_string().contains("messages"), "{refused}");

    let styled =
        r#"export default (dx) => { dx.style({ element: "nav-back" }, { hidden: true }); };"#;
    assert!(start(r#""messages""#, styled).await.is_err());
    let plugin = start(r#""appearance""#, styled).await.unwrap();
    assert_eq!(marked(&plugin), [Target::Element("nav-back".to_string())]);

    for broken in [
        "export default (",
        "export const a = 1;",
        r#"export default (dx) => { dx.style({ message: "x" }, {}); };"#,
        r#"export default (dx) => { dx.on("messageSend", () => {}); };"#,
    ] {
        assert!(
            start(r#""messages", "appearance""#, broken).await.is_err(),
            "{broken}"
        );
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_throws_keeps_nothing_and_one_that_loops_is_cut_off() {
    let throws = r#"export default (dx) => {
        dx.on("messageDelete", (event) => { event.keep(); throw new Error("no"); });
    };"#;
    let mut plugin = start(r#""messages""#, throws).await.unwrap();
    assert_eq!(
        plugin
            .on_gateway_message("s2c", &delete("7"))
            .await
            .unwrap(),
        delete("7")
    );

    let loops = r#"export default (dx) => {
        dx.on("messageDelete", () => { for (;;) {} });
    };"#;
    let mut plugin = start(r#""messages""#, loops).await.unwrap();
    for _ in 0..3 {
        assert!(plugin
            .on_gateway_message("s2c", &delete("7"))
            .await
            .is_err());
    }
    // Stopped after three failures in a row.
    assert!(!plugin.has_export(GATEWAY_MESSAGE_EXPORT));
}

#[test]
fn a_plugin_name_cannot_lead_out_of_the_plugins_folder() {
    for name in ["../x", r"..\x", "a/b", "a.b", ""] {
        let dir = tempfile::tempdir().unwrap();
        let toml = format!("name = '{name}'\nversion = \"1.0.0\"\ndescription = \"d\"\n");
        std::fs::write(dir.path().join("dexcord-plugin.toml"), toml).unwrap();
        let manifest = PluginManifest::load_from_dir(dir.path()).unwrap();
        assert!(manifest.validate().is_err(), "{name}");
    }
}

#[test]
fn the_loader_reads_a_script_plugin_by_its_main_file() {
    let plugins = tempfile::tempdir().unwrap();
    let dir = plugins.path().join("demo");
    std::fs::create_dir(&dir).unwrap();
    let toml = "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n";
    std::fs::write(dir.join("dexcord-plugin.toml"), toml).unwrap();
    std::fs::write(dir.join("main.js"), "export default () => {};").unwrap();
    // Not what a script plugin runs, whatever lies beside it.
    std::fs::write(dir.join("plugin.wasm"), b"\0asm").unwrap();

    let builtin = tempfile::tempdir().unwrap();
    let loader = PluginLoader::new(
        plugins.path().to_path_buf(),
        builtin.path().to_path_buf(),
        true,
    )
    .unwrap();
    loader.load_all().unwrap();
    let loaded = loader.get_loaded("demo").expect("the plugin is loaded");
    assert_eq!(loaded.code, b"export default () => {};");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_can_log_at_every_level() {
    let source = r#"export default (dx) => {
        dx.log.info("a");
        dx.log.warn("b");
        dx.log.error("c");
        dx.on("messageDelete", (event) => {
            event.keep();
            dx.log.info("kept");
        });
    };"#;
    let mut plugin = start(r#""messages""#, source).await.unwrap();
    assert_eq!(
        plugin
            .on_gateway_message("s2c", &delete("7"))
            .await
            .unwrap(),
        ""
    );
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_cannot_make_the_host_read_or_repeat_without_end() {
    // Its own JSON functions are the script's to replace.
    let huge = r#"export default (dx) => {
        JSON.stringify = () => '{"name":"log","level":2,"text":"' + "x".repeat(70000) + '"}';
        dx.log.info("");
    };"#;
    let why = start("", huge).await.unwrap_err().to_string();
    assert!(why.contains("64 KiB"), "{why}");

    let loud = r#"export default () => { throw new Error("x\nforged ".repeat(100000)); };"#;
    let why = start("", loud).await.unwrap_err().to_string();
    assert!(why.len() < 20_000 && !why.contains('\n'), "{}", why.len());

    for unfinished in [
        r#"export default async () => { await null; throw new Error("later"); };"#,
        "export default () => new Promise(() => {});",
    ] {
        assert!(start("", unfinished).await.is_err(), "{unfinished}");
    }

    let greedy = r#"export default () => { const all = []; for (;;) all.push("y".repeat(1e6) + all.length); };"#;
    assert!(start("", greedy).await.is_err());
}

/// The slots a plugin shows, as the items of each.
fn slots(instance: &PluginInstance) -> Vec<Vec<SlotItem>> {
    let scene = instance.scene().get();
    scene.slots.into_iter().map(|slot| slot.items).collect()
}

async fn press(plugin: &mut PluginInstance, button: u64) {
    let event = format!(r#"{{"panel":"titleBar","button":"{button}"}}"#);
    plugin.on_ui_event(&event).await.unwrap();
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_has_a_button_in_the_title_bar_and_hears_it_pressed() {
    let source = r#"export default (dx) => {
        let presses = 0;
        const handle = dx.ui.slot("titleBar", () => ({
            type: "row",
            children: [
                { type: "text", text: `${presses}` },
                { type: "button", label: "Add", onPress: () => {
                    presses += 1;
                    if (presses === 2) handle.remove();
                    handle.update();
                } },
            ],
        }));
    };"#;
    let mut plugin = start(r#""interface""#, source).await.unwrap();
    let text = |text: &str| SlotItem::Text {
        text: text.to_string(),
    };
    let [shown] = &slots(&plugin)[..] else {
        panic!("one slot");
    };
    assert_eq!(shown[0], text("0"));
    let SlotItem::Button { id, ref label } = shown[1] else {
        panic!("a button");
    };
    assert_eq!(label, "Add");
    assert!(plugin.has_export("on-ui-event"));

    press(&mut plugin, id).await;
    let [shown] = &slots(&plugin)[..] else {
        panic!("one slot");
    };
    assert_eq!(shown[0], text("1"));
    // It keeps its number: a press on the older drawing still counts.
    assert!(matches!(shown[1], SlotItem::Button { id: again, .. } if again == id));
    press(&mut plugin, id).await;
    assert!(slots(&plugin).is_empty());
    // A button that is gone does nothing.
    press(&mut plugin, id).await;
    assert!(slots(&plugin).is_empty());
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_needs_a_permission_for_a_slot_and_says_what_is_missing() {
    let slot = r#"export default (dx) => { dx.ui.slot("titleBar", () => null); };"#;
    let why = start("", slot).await.unwrap_err().to_string();
    assert!(why.contains("interface"), "{why}");

    for (source, expected) in [
        (
            r#"export default (dx) => { dx.ui.slot("composer", () => null); };"#,
            "not available yet",
        ),
        (
            r#"export default (dx) => { dx.ui.slot("titleBar", () => ({ type: "divider" })); };"#,
            "not available yet",
        ),
        (
            r##"export default (dx) => { dx.ui.slot("titleBar", () => ({ type: "text", text: "a", color: "#ff0000" })); };"##,
            "of a text is not available yet",
        ),
        (
            r#"export default (dx) => { for (let i = 0; i < 5; i++) dx.ui.slot("titleBar", () => null); };"#,
            "at most 4 slots",
        ),
    ] {
        let why = start(r#""interface""#, source)
            .await
            .unwrap_err()
            .to_string();
        assert!(why.contains(expected), "{source}: {why}");
    }
}

async fn menu_event(plugin: &mut PluginInstance, panel: &str, number: u64) {
    let event = format!(r#"{{"panel":"{panel}","button":"{number}"}}"#);
    plugin.on_ui_event(&event).await.unwrap();
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_opens_a_menu_from_its_button_and_hears_it_used_and_closed() {
    let source = r#"export default (dx) => {
        let on = false;
        dx.ui.slot("titleBar", () => ({ type: "button", label: "Menu", onPress: (press) => {
            const menu = dx.ui.menu(press, () => ({
                type: "column",
                gap: 8,
                children: [
                    { type: "toggle", label: "Hide", on, onChange: (next) => { on = next; menu.update(); } },
                    { type: "button", label: "Close", onPress: () => menu.close() },
                ],
            }));
        } }));
    };"#;
    let mut plugin = start(r#""interface""#, source).await.unwrap();
    let SlotItem::Button { id: opener, .. } = slots(&plugin)[0][0] else {
        panic!("a button");
    };
    let menu = |plugin: &PluginInstance| plugin.scene().get().menu;
    let parts = |popup: Popup| match popup.content {
        PopupNode::Column { gap, children, .. } => {
            assert_eq!(gap, Some(8.0));
            match &children[..] {
                [PopupNode::Toggle { id: toggle, on, .. }, PopupNode::Button { id: close, .. }] => {
                    (*toggle, *on, *close)
                }
                other => panic!("{other:?}"),
            }
        }
        other => panic!("{other:?}"),
    };

    press(&mut plugin, opener).await;
    let shown = menu(&plugin).expect("open");
    assert_eq!((shown.opened, shown.anchor), (1, opener));
    let (toggle, on, _) = parts(shown);
    assert!(!on);

    menu_event(&mut plugin, "menu", toggle).await;
    let (same, on, close) = parts(menu(&plugin).expect("still open"));
    assert!(on && same == toggle);

    menu_event(&mut plugin, "menu", close).await;
    assert!(menu(&plugin).is_none());
    assert!(plugin.has_export("on-ui-event"));

    // Opened anew, then closed by the user; an older closing changes nothing.
    press(&mut plugin, opener).await;
    assert_eq!(menu(&plugin).expect("open").opened, 2);
    menu_event(&mut plugin, "menuClosed", 1).await;
    assert!(menu(&plugin).is_some());
    menu_event(&mut plugin, "menuClosed", 2).await;
    assert!(menu(&plugin).is_none());
}

const SETTINGS: &str = r#"
[settings.from]
type = "string"
title = "Text to replace"
default = "a"

[settings.loud]
type = "boolean"
default = false

[settings.times]
type = "number"
default = 2
"#;

#[test]
fn a_script_manifest_declares_typed_settings() {
    let schema = manifest("", SETTINGS).unwrap().settings_schema.unwrap();
    assert_eq!(schema["properties"]["from"]["title"], "Text to replace");
    assert_eq!(schema["properties"]["times"]["default"], 2);

    for bad in [
        "[settings.x]\ntype = \"string\"\ndefault = 1",
        "[settings.x]\ntype = \"boolean\"",
        "[settings.x]\ntype = \"list\"\ndefault = []",
        "[settings.\"a b\"]\ntype = \"string\"\ndefault = \"\"",
        "[settings.x]\ntype = \"string\"\ndefault = \"\"\nsecret = true",
    ] {
        assert!(manifest("", bad).is_err(), "{bad}");
    }
}

/// A loader with one installed script plugin that has `SETTINGS`.
fn open(data: &std::path::Path) -> PluginLoader {
    let loader = PluginLoader::new(data.join("plugins"), data.join("builtin-plugins"), false)
        .unwrap()
        .with_settings_dir(data.join("plugin-settings"));
    loader.load_all().unwrap();
    loader
}

fn installed() -> (tempfile::TempDir, PluginLoader) {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("plugins").join("demo");
    std::fs::create_dir_all(&dir).unwrap();
    let toml = format!(
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n{SETTINGS}"
    );
    std::fs::write(dir.join("dexcord-plugin.toml"), toml).unwrap();
    std::fs::write(dir.join("main.js"), "export default () => {};").unwrap();
    let loader = open(data.path());
    (data, loader)
}

#[test]
fn a_setting_is_changed_from_the_text_the_user_typed() {
    let (_data, loader) = installed();
    loader.set_setting_text("demo", "from", "true").unwrap();
    loader.set_setting_text("demo", "loud", "true").unwrap();
    loader.set_setting_text("demo", "times", "2.5").unwrap();
    assert!(loader.set_setting_text("demo", "loud", "yes").is_err());
    assert!(loader.set_setting_text("demo", "times", "\"3\"").is_err());
    assert!(loader.set_setting_text("demo", "other", "1").is_err());

    let values = loader.runtime_settings("demo");
    assert_eq!(values["from"], "true");
    assert_eq!(values["loud"], "true");
    assert_eq!(values["times"], "2.5");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_reads_its_settings_with_their_types() {
    const READ: &str = r##"export default (dx) => {
        const read = (key) => `${typeof dx.settings.get(key)} ${dx.settings.get(key)}`;
        const got = [read("from"), read("loud"), read("times")].join(",");
        if (got !== "string 1,boolean false,number 7") throw new Error(got);
        dx.settings.get("other");
    };"##;
    let plugin = LoadedPlugin {
        manifest: manifest("", SETTINGS).unwrap(),
        path: std::env::temp_dir(),
        code: READ.as_bytes().to_vec(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    // A stored value that is not of its type gives the default.
    let stored = [("from", "1"), ("loud", "yes"), ("times", "7")]
        .map(|(key, value)| (key.to_string(), value.to_string()));
    let why = PluginRuntime::new()
        .unwrap()
        .instantiate_with_settings(&plugin, stored.into())
        .await
        .err()
        .unwrap()
        .to_string();
    assert!(why.contains("no setting") && why.contains("other"), "{why}");
}

#[test]
fn an_update_that_changes_one_type_costs_no_other_setting() {
    let (data, loader) = installed();
    loader.set_setting_text("demo", "from", "mine").unwrap();
    loader.set_setting_text("demo", "times", "3").unwrap();

    // The plugin now wants text where it wanted a number.
    let manifest = data.path().join("plugins/demo/dexcord-plugin.toml");
    let updated = std::fs::read_to_string(&manifest).unwrap().replace(
        "type = \"number\"\ndefault = 2",
        "type = \"string\"\ndefault = \"two\"",
    );
    std::fs::write(&manifest, updated).unwrap();
    let loader = open(data.path());

    let values = loader.runtime_settings("demo");
    assert_eq!(values["from"], "mine");
    assert_eq!(values["times"], "two");
    loader.set_setting_text("demo", "loud", "true").unwrap();
    assert_eq!(loader.runtime_settings("demo")["from"], "mine");
}

#[test]
fn a_manifest_cannot_fill_the_menu_with_settings() {
    let many: String = (0..13)
        .map(|n| format!("[settings.s{n}]\ntype = \"boolean\"\ndefault = true\n"))
        .collect();
    let long = format!(
        "[settings.x]\ntype = \"string\"\ndefault = \"{}\"",
        "x".repeat(1001)
    );
    for bad in [many, long] {
        assert!(manifest("", &bad).is_err());
    }
}
