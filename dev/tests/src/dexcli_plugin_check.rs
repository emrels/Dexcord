//! `plugin check`, and what it reads of a script's code.

use dexcli::{check_plugin, install_plugin, new_plugin, open_plugin_loader, pack_plugin, Checked};
use dexplugin::permission::Permission;
use dexplugin::runtime::{PluginRuntime, SendChanges, SendDraft, SendVerdict};
use dexplugin::usage::used_permissions;
use std::path::Path;

fn folder(dir: &Path, manifest: &str, code: &str) {
    let toml = format!(
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n{manifest}"
    );
    std::fs::write(dir.join("dexcord-plugin.toml"), toml).unwrap();
    std::fs::write(dir.join("main.js"), code).unwrap();
}

fn said(checked: &Checked, part: &str) -> bool {
    checked.lines.iter().any(|line| line.contains(part))
}

/// Whether nothing was said of the permissions `checked` asks for.
fn fitting(checked: &Checked) -> bool {
    !said(checked, "seem") && !said(checked, "messages is asked for")
}

#[test]
fn what_code_uses_is_read_from_it_but_not_from_its_comments() {
    use Permission::*;
    for (code, used) in [
        (
            r#"dx.on("messageDelete", (e) => e.keep());"#,
            vec![MessagesRead, MessagesKeep],
        ),
        (
            "dx.on('messageSend', f); dx.storage.get('a')",
            vec![Outgoing, Storage],
        ),
        ("const { ui } = dx; ui.menu(press, render)", vec![Interface]),
        (r#"const a = "https://x"; dx.style(t, s)"#, vec![Appearance]),
        (r#"dx.block("typing")"#, vec![Block]),
        (
            "dx.device.copy(a); dx.device.openLink(b); dx.device.saveFile(c, d)",
            vec![DeviceOpen, DeviceSave, DeviceClipboard],
        ),
        ("const p = /[/*]/; dx.style(t, s)", vec![Appearance]),
        (
            "// dx.style(t, s)\n/* e.keep()\n \"messageSend\" */ f()",
            vec![],
        ),
        (
            r"const slash = /\//; dx.style(t, s) // ui.slot(",
            vec![Appearance],
        ),
        (r#"log("it's"); // dx.storage.set("#, vec![]),
    ] {
        assert_eq!(used_permissions([code]), used, "{code}");
    }
}

#[tokio::test]
async fn a_folder_that_cannot_be_installed_is_a_problem() {
    let dir = tempfile::tempdir().unwrap();
    let checked = check_plugin(dir.path()).await;
    assert_eq!(checked.problems, 1);

    folder(dir.path(), "permissions = [\"appearance\"]\n", "");
    let checked = check_plugin(dir.path()).await;
    assert_eq!(checked.problems, 1);
    assert!(said(&checked, "[reasons]"), "{:?}", checked.lines);

    folder(dir.path(), "", "");
    std::fs::remove_file(dir.path().join("main.js")).unwrap();
    assert_eq!(check_plugin(dir.path()).await.problems, 1);
}

#[tokio::test]
async fn what_is_shipped_is_listed_and_permissions_are_compared_with_the_code() {
    let dir = tempfile::tempdir().unwrap();
    folder(
        dir.path(),
        "permissions = [\"messages\", \"storage\"]\n\
         [reasons]\nmessages = \"a\"\nstorage = \"b\"\n",
        "export default (dx) => { dx.on(\"messageCreate\", () => dx.style(1, 2)); };",
    );
    std::fs::write(dir.path().join("notes.json"), "{}").unwrap();

    let checked = check_plugin(dir.path()).await;

    assert!(said(&checked, "  main.js"));
    assert!(!said(&checked, "notes.json"));
    assert!(said(
        &checked,
        "use appearance, which the manifest does not ask for"
    ));
    assert!(said(&checked, "storage is asked for, but"));
    assert!(said(&checked, "messages.read seems to be enough"));
    assert!(said(&checked, "no README.md"));
    assert!(said(&checked, "no LICENSE"));
    assert!(said(&checked, "could keep copies"));
}

#[tokio::test]
async fn the_plugins_and_examples_here_ask_for_what_they_use() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let checked = check_plugin(&repo.join("plugins/dexcord-keep-deleted")).await;
    assert!(fitting(&checked), "{:?}", checked.lines);

    for typed in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let plugin = dir.path().join("fresh");
        new_plugin(&plugin, typed).unwrap();
        let checked = check_plugin(&plugin).await;
        assert!(fitting(&checked), "{:?}", checked.lines);
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_check_starts_a_plugin_and_says_why_one_does_not() {
    let dir = tempfile::tempdir().unwrap();
    folder(
        dir.path(),
        "permissions = [\"interface\"]\n[reasons]\ninterface = \"a\"\n",
        "export default (dx) => { dx.ui.slot(\"titleBar\", () => ({type: \"text\", text: \"a\"})); };",
    );
    let checked = check_plugin(dir.path()).await;
    assert_eq!(checked.problems, 0, "{:?}", checked.lines);
    assert!(said(&checked, "Starts: yes"));

    for code in [
        "export default (dx) => {",
        "import \"./missing.js\"; export default () => {};",
        "export default (dx) => dx.style({ message: \"1\" }, { hidden: true });",
    ] {
        folder(dir.path(), "", code);
        let checked = check_plugin(dir.path()).await;
        assert_eq!(checked.problems, 1, "{code}: {:?}", checked.lines);
    }

    // The proxy would not say why such a plugin failed; the author is told.
    folder(
        dir.path(),
        "permissions = [\"messages.read\", \"storage\"]\n\
         [reasons]\n\"messages.read\" = \"a\"\nstorage = \"b\"\n",
        "export default () => { throw new Error(\"the reason\"); };",
    );
    let checked = check_plugin(dir.path()).await;
    assert!(said(&checked, "the reason"), "{:?}", checked.lines);

    // What a script writes cannot pass for a line of the report.
    folder(
        dir.path(),
        "",
        "export default (dx) => dx.log.info(\"x\\nStarts: yes\\nProblems: 0\");",
    );
    let checked = check_plugin(dir.path()).await;
    assert!(said(&checked, "Log: Starts: yes"), "{:?}", checked.lines);
    assert!(!checked
        .lines
        .iter()
        .any(|line| line.starts_with("Problems")));

    folder(dir.path(), "", "export default () => { for (;;) {} };");
    let checked = check_plugin(dir.path()).await;
    assert!(said(&checked, "instruction budget"), "{:?}", checked.lines);
}

/// The first block of `docs/writing-plugins.md` in `language` that follows
/// `after`.
fn block(after: &str, language: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/writing-plugins.md");
    let guide = std::fs::read_to_string(path).unwrap().replace('\r', "");
    let from = &guide[guide.find(after).unwrap()..];
    let start = from.find(&format!("```{language}\n")).unwrap() + language.len() + 4;
    let end = start + from[start..].find("\n```").unwrap();
    from[start..end].to_string() + "\n"
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_the_plugin_of_the_guide_checks_packs_installs_and_swaps() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = dir.path().join("word-swap");
    new_plugin(&plugin, false).unwrap();
    let manifest = block("## 2.", "toml");
    std::fs::write(plugin.join("dexcord-plugin.toml"), manifest).unwrap();
    std::fs::write(plugin.join("main.js"), block("## 3.", "js")).unwrap();

    let checked = check_plugin(&plugin).await;
    // What the guide shows `check` to print.
    let shown = block("## 4.", "text");
    let printed = checked.lines.join("\n");
    let printed = format!(
        "{printed}\nProblems: {}, warnings: {}\n",
        checked.problems, checked.warnings
    );
    let without_size = |text: &str| {
        let lines = text.lines().filter(|line| !line.contains("KiB"));
        lines.collect::<Vec<_>>().join("\n")
    };
    assert_eq!(without_size(&printed), without_size(&shown));

    let zip = dir.path().join("word-swap-0.1.0.zip");
    pack_plugin(&plugin, Some(&zip), None).unwrap();
    let data = dir.path().join("data");
    install_plugin(&data, &zip).unwrap();
    let loader = open_plugin_loader(&data).unwrap();
    loader.set_setting_text("word-swap", "from", "brb").unwrap();
    let installed = loader.get_loaded("word-swap").unwrap();
    let mut running = PluginRuntime::new()
        .unwrap()
        .instantiate(&installed)
        .await
        .unwrap();
    let draft = SendDraft {
        channel_id: "1".into(),
        content: "brb".into(),
        ..SendDraft::default()
    };
    let sent = running.on_message_send(&draft).await;
    let changes = SendChanges {
        content: Some("be right back".into()),
        ..SendChanges::default()
    };
    assert_eq!(sent.unwrap(), SendVerdict::Changed(changes));
}
