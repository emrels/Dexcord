//! Script plugins: what their manifest may say, and, with the built engine
//! (`dev/build-js.ps1`), what they are given and may do:
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use dexcore::scene::Target;
use dexcore::scene::{Popup, PopupNode, SlotItem, SlotPlace};
use dexplugin::capability::{Capability, Permission};
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::{resolve_code_path, LoadedPlugin, PluginManifest};
use dexplugin::runtime::{without_kept, Blockable, PluginInstance, PluginRuntime, RuntimeOptions};
use dexplugin::storage::PluginStorages;
use dexplugin::storage::{change_holder, restore_holder};
use dexproxy::{PluginProxyInterceptor, ProxyInterceptor, RestRequest, RestRequestAction};

/// What goes on to the client of a frame once a plugin has kept what it keeps.
pub(crate) trait PassesOn {
    async fn on_gateway_message(
        &mut self,
        direction: &str,
        payload: &str,
    ) -> dexcore::DexResult<String>;
}

impl PassesOn for PluginInstance {
    async fn on_gateway_message(
        &mut self,
        direction: &str,
        payload: &str,
    ) -> dexcore::DexResult<String> {
        let kept = self.kept_of(direction, payload).await?;
        Ok(without_kept(payload, &kept))
    }
}

pub(crate) fn manifest(permissions: &str, rest: &str) -> dexcore::DexResult<PluginManifest> {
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
    for main in ["../main.js", "sub/main.js", r"C:\main.js", "main.mjs"] {
        let dir = tempfile::tempdir().unwrap();
        let toml =
            format!("name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = '{main}'\n");
        std::fs::write(dir.path().join("dexcord-plugin.toml"), toml).unwrap();
        assert!(PluginManifest::load_from_dir(dir.path()).is_err(), "{main}");
    }
}

pub(crate) async fn start(permissions: &str, source: &str) -> dexcore::DexResult<PluginInstance> {
    run(manifest(permissions, "").unwrap(), source).await
}

/// The same for a plugin whose file is TypeScript.
async fn start_typed(permissions: &str, source: &str) -> dexcore::DexResult<PluginInstance> {
    let mut manifest = manifest(permissions, "").unwrap();
    manifest.main = "main.ts".to_string();
    run(manifest, source).await
}

async fn run(manifest: PluginManifest, source: &str) -> dexcore::DexResult<PluginInstance> {
    let plugin = LoadedPlugin {
        manifest,
        path: std::env::temp_dir(),
        code: source.as_bytes().to_vec(),
        modules: Default::default(),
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

pub(crate) fn marked(instance: &PluginInstance) -> Vec<Target> {
    let styles = instance.scene().get().styles;
    styles.into_iter().map(|rule| rule.target).collect()
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_keeps_a_deleted_message_and_marks_it() {
    let mut plugin = start(r#""messages", "appearance""#, KEEP).await.unwrap();
    assert!(plugin.hears_gateway());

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
async fn script_keeps_nothing_without_the_permission_to() {
    let asking = r#"export default (dx) => {
        dx.on("messageDelete", (event) => {
            if ("mayKeep" in event) throw new Error("not the plugin's to see");
            event.keep();
        });
    };"#;
    // One that writes the engine's answer itself.
    let forging = r#"export default (dx) => {
        dx.on("messageDelete", () => {});
        JSON.stringify = () => '{"keep":true}';
    };"#;
    for source in [asking, forging] {
        let mut plugin = start(r#""messages.read", "appearance""#, source)
            .await
            .unwrap();
        let frame = delete("7");
        assert_eq!(
            plugin.on_gateway_message("s2c", &frame).await.unwrap(),
            frame,
            "{source}"
        );
    }
    let mut plugin = start(r#""messages.read", "messages.keep""#, asking)
        .await
        .unwrap();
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
async fn script_runs_without_an_optional_permission_and_can_tell() {
    let asking = r#"export default (dx) => {
        const has = dx.permissions.has("storage");
        dx.style({ element: has ? "with" : "without" }, { hidden: true });
        if (has) dx.storage.set("a", 1);
        let unknown = "";
        try { dx.permissions.has("everything"); } catch (error) { unknown = "refused"; }
        dx.style({ element: unknown }, { hidden: true });
    };"#;
    let manifest = manifest(r#""appearance""#, "optional_permissions = [\"storage\"]\n").unwrap();
    for (refused, name) in [(&[][..], "with"), (&[Permission::Storage][..], "without")] {
        let plugin = run(manifest.without(refused), asking).await.unwrap();
        assert_eq!(
            marked(&plugin),
            [name, "refused"].map(|name| Target::Element(name.to_string()))
        );
    }
}

/// `source` as `demo`, asking for `manifest`, without `refused`.
fn without(
    manifest: &PluginManifest,
    refused: &[Permission],
    source: &str,
) -> Vec<(LoadedPlugin, std::collections::HashMap<String, String>)> {
    let plugin = LoadedPlugin {
        manifest: manifest.without(refused),
        path: std::env::temp_dir(),
        code: source.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    vec![(plugin, Default::default())]
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_loses_at_once_what_the_user_takes_back() {
    let manifest = manifest(
        "",
        "optional_permissions = [\"appearance\", \"interface\"]\n",
    )
    .unwrap();
    let marking = r#"export default (dx) => {
        if (dx.permissions.has("appearance")) dx.style({ element: "a" }, { hidden: true });
    };"#;
    let running =
        PluginProxyInterceptor::from_plugins(without(&manifest, &[Permission::Interface], marking))
            .await
            .unwrap();
    assert_eq!(running.scenes().await.len(), 1);

    // Both need the same part of the host: only the permissions tell them apart.
    let swapped = without(&manifest, &[Permission::Appearance], marking);
    running.sync(swapped).await.unwrap();
    assert!(running.scenes().await.is_empty());

    // A plugin that fails to start with less does not stay on with more.
    let insisting = r#"export default (dx) => {
        if (!dx.permissions.has("appearance")) throw new Error("no");
    };"#;
    running
        .sync(without(&manifest, &[], insisting))
        .await
        .unwrap();
    assert_eq!(running.plugin_names(), ["demo"]);
    running
        .sync(without(&manifest, &[Permission::Appearance], insisting))
        .await
        .unwrap();
    assert!(running.plugin_names().is_empty());
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_starts_again_when_what_it_reads_of_itself_changes() {
    let marking = r#"export default (dx) => {
        dx.style({ element: dx.plugin.metadata.mark }, { hidden: true });
    };"#;
    let marking_as = |mark: &str| {
        let rest = format!("[metadata]\nmark = \"{mark}\"\n");
        without(&manifest(r#""appearance""#, &rest).unwrap(), &[], marking)
    };
    let running = PluginProxyInterceptor::from_plugins(marking_as("first"))
        .await
        .unwrap();
    // Only the manifest differs, not a file that runs.
    running.sync(marking_as("second")).await.unwrap();
    let scenes = running.scenes().await;
    let targets: Vec<_> = scenes[0].styles.iter().map(|rule| &rule.target).collect();
    assert_eq!(targets, [&Target::Element("second".to_string())]);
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
        modules: Default::default(),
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
    assert!(!plugin.hears_gateway());
}

#[test]
fn a_plugin_name_cannot_lead_out_of_the_plugins_folder() {
    for name in ["../x", r"..\x", "a/b", "a.b", ""] {
        let dir = tempfile::tempdir().unwrap();
        let toml = format!(
            "name = '{name}'\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n"
        );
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
    assert!(plugin.has_interface());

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
            r#"export default (dx) => { dx.ui.slot("userPanel", () => null); };"#,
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
    assert!(plugin.has_interface());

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
        modules: Default::default(),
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

#[test]
fn outgoing_asks_for_the_requests() {
    let manifest = manifest(r#""outgoing""#, "").unwrap();
    assert_eq!(manifest.capabilities, [Capability::Rest]);
}

const CHANNEL: &str = "/api/v9/channels/7/messages";

fn send(method: &str, uri: &str, body: &str) -> RestRequest {
    RestRequest {
        method: method.into(),
        uri: uri.into(),
        host: "discord.com".into(),
        headers: http::HeaderMap::new(),
        body: body.as_bytes().to_vec(),
    }
}

/// What goes out for `request` with a plugin of `source` running: the body, or
/// `None` when the message is stopped.
async fn sent(source: &str, request: RestRequest) -> Option<serde_json::Value> {
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(start(r#""outgoing""#, source).await.unwrap());
    let original = request.body.clone();
    let body = match interceptor.on_rest_request(request).await {
        RestRequestAction::Pass => original,
        RestRequestAction::Modify(request) => request.body,
        RestRequestAction::Respond(answer) => {
            assert_eq!(answer.status, 400);
            return None;
        }
    };
    serde_json::from_slice(&body).ok()
}

const SHOUT: &str = r#"export default (dx) => {
    dx.on("messageSend", (draft) => {
        if (draft.content.includes("secret")) draft.cancel();
        draft.content = `${draft.editing ? "edit" : "new"} ${draft.channelId} ${draft.content}`;
    });
};"#;

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_changes_and_stops_what_the_user_sends() {
    let body = r#"{"content":"hi","nonce":"1"}"#;
    let new = sent(SHOUT, send("POST", CHANNEL, body)).await.unwrap();
    assert_eq!(
        new,
        serde_json::json!({ "content": "new 7 hi", "nonce": "1" })
    );

    let one = format!("{CHANNEL}/8");
    let edit = sent(SHOUT, send("PATCH", &one, body)).await.unwrap();
    assert_eq!(edit["content"], "edit 7 hi");

    let post = r#"{"name":"t","message":{"content":"hi"}}"#;
    let post = sent(SHOUT, send("POST", "/api/v9/channels/7/threads", post));
    assert_eq!(post.await.unwrap()["message"]["content"], "new 7 hi");

    // A message of attachments alone is asked about too.
    let files = r#"{"attachments":[{"id":"0"}]}"#;
    let files = sent(SHOUT, send("POST", CHANNEL, files)).await.unwrap();
    assert_eq!(files["content"], "new 7 ");

    let secret = send("POST", CHANNEL, r#"{"content":"a secret"}"#);
    assert_eq!(sent(SHOUT, secret).await, None);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_is_not_shown_a_draft_of_a_private_request() {
    let shown = sent(SHOUT, send("POST", CHANNEL, r#"{"content":"hi"}"#)).await;
    assert_eq!(shown.unwrap()["content"], "new 7 hi");

    // To a host that is not the API, or with a field that carries a secret:
    // the message goes out as it was and the script cannot stop it.
    let mut elsewhere = send("POST", CHANNEL, r#"{"content":"a secret"}"#);
    elsewhere.host = "example.com".into();
    let went = sent(SHOUT, elsewhere).await.unwrap();
    assert_eq!(went["content"], "a secret");
    for field in ["password", "new_password", "code"] {
        let body = format!(r#"{{"content":"a secret","{field}":"x"}}"#);
        let went = sent(SHOUT, send("POST", CHANNEL, &body)).await.unwrap();
        assert_eq!(went["content"], "a secret", "{field}");
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_sees_and_changes_how_a_message_goes_out() {
    // Says what it was shown in the text, and turns each of the rest round.
    const TURN: &str = r#"export default (dx) => {
        dx.on("messageSend", (draft) => {
            const names = draft.attachments.map((file) => file.name);
            draft.content = JSON.stringify([draft.silent, draft.mentionReply, names]);
            draft.silent = !draft.silent;
            draft.mentionReply = !draft.mentionReply;
            draft.attachments.forEach((file, i) => (file.name = `file${i}`));
        });
    };"#;

    let body = serde_json::json!({
        "content": "",
        "flags": 4,
        "message_reference": { "message_id": "9" },
        "attachments": [{ "id": "0", "filename": "me.png" }, { "id": "1", "filename": "b.txt" }],
    });
    let new = sent(TURN, send("POST", CHANNEL, &body.to_string())).await;
    let new = new.unwrap();
    assert_eq!(new["content"], r#"[false,true,["me.png","b.txt"]]"#);
    assert_eq!(new["flags"], 4 | 4096);
    assert_eq!(
        new["allowed_mentions"],
        serde_json::json!({ "parse": ["users", "roles", "everyone"], "replied_user": false })
    );
    assert_eq!(new["attachments"][0]["filename"], "file0");
    assert_eq!(
        new["attachments"][1],
        serde_json::json!({ "id": "1", "filename": "file1" })
    );

    // A silent reply without a mention; what else it allows stays as it was.
    let body = serde_json::json!({
        "content": "",
        "flags": 4096,
        "message_reference": { "type": 0, "message_id": "9" },
        "allowed_mentions": { "parse": [], "replied_user": false },
    });
    let new = sent(TURN, send("POST", CHANNEL, &body.to_string())).await;
    let new = new.unwrap();
    assert_eq!(new["content"], "[true,false,[]]");
    assert_eq!(new["flags"], 0);
    assert_eq!(
        new["allowed_mentions"],
        serde_json::json!({ "parse": [], "replied_user": true })
    );

    // A forward replies to nobody, and an edit changes none of these.
    let forward = r#"{"message_reference":{"type":1,"message_id":"9"}}"#;
    let new = sent(TURN, send("POST", CHANNEL, forward)).await.unwrap();
    assert_eq!(new["content"], "[false,null,[]]");
    assert_eq!(new.get("allowed_mentions"), None);
    let edit = r#"{"content":"x","flags":4,"message_reference":{"message_id":"9"}}"#;
    let one = format!("{CHANNEL}/8");
    let edit = sent(TURN, send("PATCH", &one, edit)).await.unwrap();
    assert_eq!(edit["content"], "[false,null,[]]");
    assert_eq!(edit["flags"], 4);
    assert_eq!(edit.get("allowed_mentions"), None);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_cannot_answer_its_way_past_what_a_message_is() {
    // The script writes the answer itself, around what `send.js` would allow.
    const FORGE: &str = r#"export default (dx) => {
        dx.on("messageSend", () => {
            JSON.stringify = () => '{"silent":true,"mentionReply":false,"names":["n.png"]}';
        });
    };"#;
    let edit = r#"{"content":"x","attachments":[{"id":"0","filename":"a.png"}]}"#;
    let one = format!("{CHANNEL}/8");
    let new = sent(FORGE, send("PATCH", &one, edit)).await.unwrap();
    assert_eq!(
        new,
        serde_json::from_str::<serde_json::Value>(edit).unwrap()
    );

    let forward = r#"{"message_reference":{"type":1,"message_id":"9"}}"#;
    let new = sent(FORGE, send("POST", CHANNEL, forward)).await.unwrap();
    assert_eq!(new.get("allowed_mentions"), None);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_keeps_a_spoiler_hidden_and_sets_a_forum_post() {
    const RENAME: &str = r#"export default (dx) => {
        dx.on("messageSend", (draft) => {
            draft.silent = true;
            draft.attachments.forEach((file) => (file.name = "file.png"));
        });
        // What the next one set before it failed is not used.
        dx.on("messageSend", (draft) => {
            draft.silent = false;
            draft.attachments.forEach((file) => (file.name = "other.png"));
            throw new Error("no");
        });
    };"#;
    let post = serde_json::json!({ "name": "t", "message": {
        "content": "", "attachments": [{ "filename": "SPOILER_me.png" }],
    }});
    let post = send("POST", "/api/v9/channels/7/threads", &post.to_string());
    let new = sent(RENAME, post).await.unwrap();
    assert_eq!(new["message"]["flags"], 4096);
    assert_eq!(
        new["message"]["attachments"][0]["filename"],
        "SPOILER_file.png"
    );
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_cannot_make_a_path_of_a_file_name() {
    const PATHS: &str = r#"export default (dx) => {
        dx.on("messageSend", (draft) => {
            const names = ["../up.exe", "a\\b", "", "..", "x".repeat(300), "fine.png"];
            draft.attachments.forEach((file, i) => (file.name = names[i]));
        });
    };"#;
    let files: Vec<_> = (0..6)
        .map(|i| serde_json::json!({ "filename": format!("{i}.png") }))
        .collect();
    let body = serde_json::json!({ "attachments": files }).to_string();
    let new = sent(PATHS, send("POST", CHANNEL, &body)).await.unwrap();
    let names: Vec<&str> = (new["attachments"].as_array().unwrap().iter())
        .map(|file| file["filename"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["0.png", "1.png", "2.png", "3.png", "4.png", "fine.png"]
    );
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_is_asked_only_about_messages_being_written() {
    const NEVER: &str = r#"export default (dx) => {
        dx.on("messageSend", (draft) => draft.cancel());
    };"#;
    let mut never = PluginProxyInterceptor::new();
    never.add_plugin(start(r#""outgoing""#, NEVER).await.unwrap());
    let body = r#"{"content":"hi"}"#;
    let stopped = |action| matches!(action, RestRequestAction::Respond(_));
    let message = send("POST", CHANNEL, body);
    assert!(stopped(never.on_rest_request(message).await));
    for (method, uri, body) in [
        ("GET", CHANNEL.to_string(), body),
        ("PUT", CHANNEL.to_string(), body),
        ("POST", format!("{CHANNEL}/bulk-delete"), body),
        ("POST", "/api/v9/channels/7/typing".to_string(), body),
        ("POST", "/api/v9/channels/x/messages".to_string(), body),
        ("PATCH", format!("{CHANNEL}/8"), r#"{"flags":4}"#),
        ("POST", CHANNEL.to_string(), "--boundary"),
    ] {
        let action = never.on_rest_request(send(method, &uri, body)).await;
        assert!(!stopped(action), "{method} {uri}");
    }

    // Half a character is replaced, not a reason to lose the change.
    const CUT: &str = r#"export default (dx) => {
        dx.on("messageSend", (draft) => { draft.content = "a \ud83d"; });
    };"#;
    let cut = sent(CUT, send("POST", CHANNEL, body)).await.unwrap();
    assert_eq!(cut["content"], "a \u{fffd}");

    // One that throws, or changes its mind too late, changes nothing.
    const LATE: &str = r#"export default (dx) => {
        dx.on("messageSend", (draft) => { draft.content = "gone"; throw new Error("no"); });
        dx.on("messageSend", async (draft) => {
            await 0;
            draft.content = "late";
            draft.cancel();
        });
    };"#;
    let kept = sent(LATE, send("POST", CHANNEL, body)).await.unwrap();
    assert_eq!(kept["content"], "hi");
}

async fn start_storing(
    storages: &PluginStorages,
    folder: &std::path::Path,
    permissions: &str,
    source: &str,
) -> dexcore::DexResult<PluginInstance> {
    let plugin = LoadedPlugin {
        manifest: manifest(permissions, "").unwrap(),
        path: folder.to_path_buf(),
        code: source.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let options = RuntimeOptions {
        storages: storages.clone(),
        // Filling a whole storage takes more than the budget of one call.
        fuel_limit: 500_000_000,
        ..RuntimeOptions::default()
    };
    let runtime = PluginRuntime::with_options(options).unwrap();
    runtime.instantiate(&plugin).await
}

/// Counts how often it was started and remembers the last deleted message.
const COUNT: &str = r#"export default (dx) => {
    const runs = (dx.storage.get("runs") ?? 0) + 1;
    dx.storage.set("runs", runs);
    dx.storage.set("nothing", null);
    if (dx.storage.get("missing") !== undefined || dx.storage.get("nothing") !== null) {
        throw new Error("wrong values");
    }
    dx.storage.delete("nothing");
    dx.style({ element: "run-" + runs }, { hidden: true });
    dx.on("messageDelete", ({ id }) => dx.storage.set("last", { id }));
};"#;

const COUNTING: &str = r#""storage", "messages", "appearance""#;

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_storage_is_kept_between_runs_and_shared_by_instances() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("storage.json");
    let storages = PluginStorages::on_disk();
    let start = |storages| start_storing(storages, dir.path(), COUNTING, COUNT);
    let mut first = start(&storages).await.unwrap();
    // One that replaces it while it still runs sees what it wrote since.
    first.on_gateway_message("s2c", &delete("7")).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        r#"{"last":{"id":"7"},"runs":1}"#
    );
    let second = start(&storages).await.unwrap();
    assert_eq!(marked(&second), [Target::Element("run-2".to_string())]);
    drop((first, second));

    let later = start(&PluginStorages::on_disk()).await.unwrap();
    assert_eq!(marked(&later), [Target::Element("run-3".to_string())]);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_storage_of_an_uninstalled_plugin_is_not_written_again() {
    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join("plugins").join("demo");
    std::fs::create_dir_all(&folder).unwrap();
    let storages = PluginStorages::on_disk();
    let mut running = start_storing(&storages, &folder, COUNTING, COUNT)
        .await
        .unwrap();

    // It still hears events until the proxy notices.
    assert!(dexcli::uninstall_plugin(data.path(), "demo").unwrap());
    running
        .on_gateway_message("s2c", &delete("7"))
        .await
        .unwrap();
    assert!(!folder.exists());

    // One installed again in the same place while it still runs starts empty.
    std::fs::create_dir_all(&folder).unwrap();
    let again = start_storing(&storages, &folder, COUNTING, COUNT)
        .await
        .unwrap();
    assert_eq!(marked(&again), [Target::Element("run-1".to_string())]);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_storage_that_passed_to_another_plugin_is_out_of_reach() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("storage.json");
    let storages = PluginStorages::on_disk();
    let start = || start_storing(&storages, dir.path(), COUNTING, COUNT);
    let mut first = start().await.unwrap();
    let stored = std::fs::read_to_string(&file).unwrap();

    // It passes to another plugin while the first still runs, which then finds
    // a file that is not its own.
    let before = change_holder(dir.path()).unwrap();
    std::fs::write(&file, r#"{"runs":40}"#).unwrap();
    first.on_gateway_message("s2c", &delete("7")).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"runs":40}"#);

    // The one that comes in its place reads that file and shares nothing.
    let second = start().await.unwrap();
    assert_eq!(marked(&second), [Target::Element("run-41".to_string())]);
    first.on_gateway_message("s2c", &delete("8")).await.unwrap();
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(!written.contains("last"), "{written}");
    drop(second);

    // Where it did not pass on after all, the first has its own again.
    restore_holder(dir.path(), before.as_deref()).unwrap();
    std::fs::write(&file, &stored).unwrap();
    first.on_gateway_message("s2c", &delete("9")).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        r#"{"last":{"id":"9"},"runs":1}"#
    );
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_storage_gives_back_what_it_was_given() {
    let dir = tempfile::tempdir().unwrap();
    // A number that loses its last digits to a careless reader, and half of
    // an emoji, which cannot be written to a file.
    let source = r#"export default (dx) => {
        const half = "\u{1F600}".slice(0, 1);
        dx.storage.set("f", 235.30164884184566);
        dx.storage.set("half", ["a" + half, "\\ud800", "\u{1F600}"]);
        if (dx.storage.get("f") !== 235.30164884184566) throw new Error("number changed");
        const [cut, typed, whole] = dx.storage.get("half");
        if (cut !== "a\uFFFD" || typed !== "\\ud800" || whole !== "\u{1F600}") {
            throw new Error("text changed");
        }
    };"#;
    for _ in 0..2 {
        start_storing(
            &PluginStorages::on_disk(),
            dir.path(),
            r#""storage""#,
            source,
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_storage_has_limits_and_needs_its_permission() {
    let dir = tempfile::tempdir().unwrap();
    let storages = PluginStorages::on_disk();
    let source = r#"export default (dx) => {
        const refused = (key, value) => {
            try { dx.storage.set(key, value); } catch (error) { return true; }
            return false;
        };
        const big = "x".repeat(60000);
        for (let i = 0; i < 4; i++) dx.storage.set("k" + i, big);
        if (!refused("k4", big)) throw new Error("no total limit");
        if (!refused("n".repeat(129), 1)) throw new Error("no name limit");
        if (!refused("u", undefined)) throw new Error("undefined was taken");
        if (!refused("h", "x".repeat(70000))) throw new Error("no request limit");
        dx.storage.set("k0", "smaller");
        dx.storage.set("k4", big);
        // What takes more room in the file than in memory counts as it does there.
        for (let i = 0; i < 4000; i++) {
            if (refused("\u0001".repeat(100) + i, 1)) return;
        }
        throw new Error("no limit for names that grow");
    };"#;
    start_storing(&storages, dir.path(), r#""storage""#, source)
        .await
        .unwrap();
    let written = std::fs::metadata(dir.path().join("storage.json")).unwrap();
    assert!(written.len() <= 256 * 1024 + 2, "{}", written.len());

    let reads = r#"export default (dx) => { dx.storage.get("k0"); };"#;
    let refused = start_storing(&storages, dir.path(), "", reads)
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("storage"), "{refused}");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_storage_does_not_reach_the_log_through_a_failure_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let source = r#"export default (dx) => {
        dx.storage.set("m", "a private message");
        throw new Error(dx.storage.get("m"));
    };"#;
    let storages = PluginStorages::on_disk();
    let start = |permissions| start_storing(&storages, dir.path(), permissions, source);
    let hidden = start(r#""storage", "messages""#).await.unwrap_err();
    assert!(!hidden.to_string().contains("private"), "{hidden}");
    let shown = start(r#""storage""#).await.unwrap_err();
    assert!(shown.to_string().contains("private"), "{shown}");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_storage_that_is_damaged_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("storage.json"), "{broken").unwrap();
    let plugin = start_storing(&PluginStorages::on_disk(), dir.path(), COUNTING, COUNT)
        .await
        .unwrap();
    assert_eq!(marked(&plugin), [Target::Element("run-1".to_string())]);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("storage.json.bak")).unwrap(),
        "{broken"
    );
}

#[test]
fn storing_and_reading_messages_is_warned_about() {
    let warned = |permissions| {
        let lines = dexcli::permission_lines(&manifest(permissions, "").unwrap());
        lines.iter().any(|line| line.contains("copies"))
    };
    assert!(warned(r#""storage", "messages""#));
    assert!(warned(r#""outgoing", "storage""#));
    assert!(warned(r#""storage", "messages.read""#));
    assert!(!warned(r#""storage", "appearance""#));
    assert!(!warned(r#""messages""#));
    let stores = manifest(r#""storage""#, "").unwrap();
    assert_eq!(stores.capabilities, [Capability::Storage]);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_of_a_new_plugin_shows_its_button_and_counts() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("my-plugin");
    dexcli::new_plugin(&folder, false).unwrap();
    let plugin = LoadedPlugin {
        manifest: PluginManifest::load_from_dir(&folder).unwrap(),
        code: std::fs::read(folder.join("main.js")).unwrap(),
        path: folder,
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let mut running = PluginRuntime::new()
        .unwrap()
        .instantiate(&plugin)
        .await
        .unwrap();
    let label = |running: &PluginInstance| match &slots(running)[0][0] {
        SlotItem::Button { id, label } => (*id, label.clone()),
        other => panic!("{other:?}"),
    };
    let (button, shown) = label(&running);
    assert_eq!(shown, "Pressed 0");
    press(&mut running, button).await;
    assert_eq!(label(&running).1, "Pressed 1");
}

const TYPED: &str = r##"import type { Plugin, MessageDeleteEvent } from "dexcord";

interface Look<T extends string = string> {
    readonly background: T;
}

const RED = { background: "#5c1a1a" } satisfies Look;

const plugin: Plugin = (dx) => {
    const seen: Array<string> = [];
    dx.on("messageDelete", (event: MessageDeleteEvent): void => {
        event.keep!();
        seen.push(event.id as string);
        dx.style({ message: event.id }, RED);
    });
};

export default plugin;"##;

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_written_in_typescript_runs_without_its_types() {
    let mut plugin = start_typed(r#""messages", "appearance""#, TYPED)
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

    // A .js file is not TypeScript.
    assert!(start(r#""messages", "appearance""#, TYPED).await.is_err());
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_in_typescript_says_the_line_of_what_is_wrong() {
    // Lines 1 to 4 are blanked, not removed.
    let typed = "type A = {\n  b: string;\n};\n\n";
    for (source, line) in [
        (
            "export default (dx) => {\n  throw new Error(\"boom\");\n};",
            ":6:",
        ),
        (
            "enum Colour { Red }\nexport default () => {};",
            "line 5, column 1:",
        ),
        ("export default () => {\n  let = ;\n};", "line 6, column 9:"),
    ] {
        let error = start_typed("", &format!("{typed}{source}"))
            .await
            .map(|_| ())
            .unwrap_err()
            .to_string();
        assert!(error.contains(line), "{line} not in {error}");
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_of_the_new_typescript_plugin_runs() {
    let source = include_str!("../../../crates/dexcli/src/template/main.ts");
    start_typed(r#""interface""#, source).await.unwrap();
}

/// A mistake in the TypeScript is found before any of the file runs, so it is
/// said even by a plugin whose own reasons are not shown.
#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_in_typescript_says_what_is_wrong_even_if_it_may_keep_messages() {
    let error = start_typed(
        r#""messages", "storage""#,
        "enum Colour { Red }\nexport default () => {};",
    )
    .await
    .map(|_| ())
    .unwrap_err()
    .to_string();
    assert!(error.contains("line 1, column"), "{error}");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_in_a_large_file_still_loads() {
    let mut source: String = (0..8000)
        .map(|i| format!("const c{i} = \"some text {i}\";\n"))
        .collect();
    source += "export default () => {};";
    start("", &source).await.unwrap();
    start_typed("", &source).await.unwrap();
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_has_a_button_at_the_message_box() {
    let source = r#"export default (dx) => {
        let presses = 0;
        const handle = dx.ui.slot("composer", () => ({
            type: "button",
            label: `${presses}`,
            onPress: () => {
                presses += 1;
                handle.update();
            },
        }));
    };"#;
    let mut plugin = start(r#""interface""#, source).await.unwrap();
    let [slot] = &plugin.scene().get().slots[..] else {
        panic!("one slot");
    };
    assert_eq!(slot.place, SlotPlace::Composer);
    let SlotItem::Button { id, .. } = slot.items[0] else {
        panic!("a button");
    };
    let event = format!(r#"{{"plugin":"demo","panel":"composer","button":"{id}"}}"#);
    plugin.on_ui_event(&event).await.unwrap();
    let shown = plugin.scene().get().slots;
    assert!(matches!(&shown[0].items[0], SlotItem::Button { label, .. } if label == "1"));

    let userpanel = r#"export default (dx) => { dx.ui.slot("userPanel", () => null); };"#;
    assert!(start(r#""interface""#, userpanel).await.is_err());
}

/// The examples that come with the API definition run as they are written.
#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_examples_of_the_api_definition_run() {
    let keep = include_str!("../../../crates/dexplugin/api/examples/keep-deleted-messages.ts");
    let mut plugin = start_typed(r#""messages", "appearance""#, keep)
        .await
        .unwrap();
    plugin
        .on_gateway_message("s2c", &delete("7"))
        .await
        .unwrap();
    assert_eq!(marked(&plugin), [Target::Message("7".to_string())]);

    let rewrite = include_str!("../../../crates/dexplugin/api/examples/rewrite-outgoing.ts");
    let settings = "[settings.from]\ntype = \"string\"\ndefault = \"cat\"\n\
                    [settings.to]\ntype = \"string\"\ndefault = \"dog\"\n";
    let mut rewriting = manifest(r#""outgoing""#, settings).unwrap();
    rewriting.main = "main.ts".to_string();
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(run(rewriting, rewrite).await.unwrap());
    let request = send("POST", CHANNEL, r#"{"content":"a cat"}"#);
    let RestRequestAction::Modify(out) = interceptor.on_rest_request(request).await else {
        panic!("the message is rewritten");
    };
    let body: serde_json::Value = serde_json::from_slice(&out.body).unwrap();
    assert_eq!(body["content"], "a dog");

    let quiet = include_str!("../../../crates/dexplugin/api/examples/quiet.ts");
    let setting = "[settings.typing]\ntype = \"boolean\"\ndefault = true\n";
    let mut quiet_manifest = manifest(r#""block""#, setting).unwrap();
    quiet_manifest.main = "main.ts".to_string();
    let plugin = run(quiet_manifest, quiet).await.unwrap();
    assert!(plugin.blocks(Blockable::Typing) && plugin.blocks(Blockable::Analytics));

    let menu = include_str!("../../../crates/dexplugin/api/examples/title-bar-menu.ts");
    let mut plugin = start_typed(r#""interface", "appearance""#, menu)
        .await
        .unwrap();
    let SlotItem::Button { id, .. } = slots(&plugin)[0][0] else {
        panic!("a button");
    };
    press(&mut plugin, id).await;
    let Popup { content, .. } = plugin.scene().get().menu.expect("a menu");
    let PopupNode::Column { children, .. } = content else {
        panic!("a column");
    };
    let PopupNode::Toggle { id, .. } = children[0] else {
        panic!("a toggle");
    };
    menu_event(&mut plugin, "menu", id).await;
    assert_eq!(plugin.scene().get().styles.len(), 2);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_reads_what_its_manifest_says_and_cannot_change_it() {
    let rest = r##"
title = "Demo plugin"
author = "Ayla"
authors = [{ name = "Bora", url = "https://example.com" }]
tags = ["one", "two"]
optional_permissions = ["storage"]
[reasons]
storage = "To test"
[metadata]
colour = "#ff0000"
nested = { list = [1, 2] }
"##;
    let full = manifest(r#""appearance""#, rest).unwrap();
    let check = r#"export default (dx) => {
        const own = dx.plugin;
        const told = [
            own.name, own.version, own.description, own.title,
            own.authors.map((author) => author.name).join("+"), own.authors[1].url,
            own.tags.join("+"), own.permissions.join("+"),
            own.metadata.colour, own.metadata.nested.list.join("+"),
            String("license" in own), String(dx.plugin === own),
        ].join(" ");
        if (told !== "EXPECTED") throw new Error(told);
        for (const change of [
            () => { own.version = "9"; },
            () => { own.tags.push("three"); },
            () => { own.metadata.nested.list[0] = 9; },
        ]) {
            let refused = false;
            try { change(); } catch (error) { refused = true; }
            if (!refused) throw new Error("changed");
        }
    };"#;
    let told = |permissions: &str| {
        check.replace(
            "EXPECTED",
            &format!(
                "demo 1.0.0 d Demo plugin Ayla+Bora https://example.com one+two {permissions} \
                 #ff0000 1+2 false true"
            ),
        )
    };
    run(full.clone(), &told("appearance+storage"))
        .await
        .unwrap();
    // A refused optional permission is not held.
    let narrowed = full.without(&[Permission::Storage]);
    run(narrowed, &told("appearance")).await.unwrap();
}
