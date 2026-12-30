//! A plugin runs only with what the user accepted of it.

use dexcli::{ask_consent, configured_plugins, open_plugin_loader};
use dexplugin::capability::Permission;
use dexplugin::grant::{Grant, Grants};
use dexplugin::manifest::PluginManifest;
use dexplugin::permission;
use std::path::Path;
use tempfile::{tempdir, TempDir};

/// Write a script plugin `demo` asking for `rest` under `data_dir`.
fn write(data_dir: &Path, rest: &str) {
    let dir = data_dir.join("plugins").join("demo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("dexcord-plugin.toml"),
        format!(
            "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n{rest}"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("main.js"), "export default () => {};").unwrap();
}

const ASKING: &str = "permissions = [\"appearance\"]\noptional_permissions = [\"storage\"]\n\
                      [reasons]\nappearance = \"a\"\nstorage = \"s\"\n";

fn installed() -> (TempDir, PluginManifest) {
    let data = tempdir().unwrap();
    write(data.path(), ASKING);
    let manifest = open_plugin_loader(data.path())
        .unwrap()
        .get("demo")
        .unwrap();
    (data, manifest)
}

/// What the plugin holds when it runs; `None` if it does not.
fn held(data_dir: &Path) -> Option<Vec<Permission>> {
    let loader = open_plugin_loader(data_dir).unwrap();
    configured_plugins(&loader)
        .first()
        .map(|(plugin, _)| plugin.manifest.held())
}

#[test]
fn a_plugin_is_off_until_accepted_and_after_that_is_taken_back() {
    let (data, manifest) = installed();
    assert!(manifest.enabled_by_default);
    assert_eq!(held(data.path()), None);
    let loader = open_plugin_loader(data.path()).unwrap();
    let why = loader.enable("demo").unwrap_err().to_string();
    assert!(why.contains("plugin accept demo"), "{why}");

    loader.accept(&manifest, &[]).unwrap();
    assert_eq!(
        held(data.path()),
        Some(vec![Permission::Appearance, Permission::Storage])
    );
    assert!(loader.revoke("demo").unwrap());
    assert_eq!(held(data.path()), None);
    assert!(!loader.revoke("demo").unwrap());
}

#[test]
fn the_user_is_asked_once_and_again_when_it_needs_more() {
    let (data, manifest) = installed();
    let loader = open_plugin_loader(data.path()).unwrap();
    assert!(loader.awaits_answer("demo"));
    assert!(!loader.awaits_answer("nobody"));

    loader.revoke("demo").unwrap();
    assert!(!loader.awaits_answer("demo"));
    assert_eq!(held(data.path()), None);

    loader.accept(&manifest, &[]).unwrap();
    assert!(!loader.awaits_answer("demo"));
    write(
        data.path(),
        "permissions = [\"outgoing\"]\n[reasons]\noutgoing = \"o\"\n",
    );
    let loader = open_plugin_loader(data.path()).unwrap();
    assert!(loader.awaits_answer("demo"));
}

#[test]
fn a_refused_permission_is_not_held() {
    let (data, manifest) = installed();
    let loader = open_plugin_loader(data.path()).unwrap();
    loader.accept(&manifest, &[Permission::Storage]).unwrap();
    assert_eq!(held(data.path()), Some(vec![Permission::Appearance]));
}

#[test]
fn a_manifest_that_asks_for_more_needs_accepting_again() {
    let (data, manifest) = installed();
    open_plugin_loader(data.path())
        .unwrap()
        .accept(&manifest, &[])
        .unwrap();

    // Something more that it can do without: it runs without it.
    write(
        data.path(),
        "permissions = [\"appearance\"]\noptional_permissions = [\"storage\", \"interface\"]\n\
         [reasons]\nappearance = \"a\"\nstorage = \"s\"\ninterface = \"i\"\n",
    );
    assert_eq!(
        held(data.path()),
        Some(vec![Permission::Appearance, Permission::Storage])
    );

    // Something more that it needs: it does not run, and the question says
    // which part is more than was allowed.
    write(
        data.path(),
        "permissions = [\"appearance\", \"outgoing\"]\n\
         [reasons]\nappearance = \"a\"\noutgoing = \"o\"\n",
    );
    assert_eq!(held(data.path()), None);
    let loader = open_plugin_loader(data.path()).unwrap();
    let manifest = loader.get("demo").unwrap();
    let before = loader.granted("demo").unwrap();
    assert!(before.exceeded_by(&manifest, Permission::Outgoing));
    assert!(!before.exceeded_by(&manifest, Permission::Appearance));
    let mut out = Vec::new();
    let answers = &mut "y\ny\n".as_bytes();
    let refused = ask_consent(&manifest, Some(&before), answers, &mut out).unwrap();
    let said = String::from_utf8(out).unwrap();
    assert!(said.contains("Needs more:  outgoing,"), "{said}");
    assert!(!said.contains("Needs more:  appearance"), "{said}");

    // Accepted, it runs with what it now asks for.
    loader.accept(&manifest, &refused.unwrap()).unwrap();
    assert_eq!(
        held(data.path()),
        Some(vec![Permission::Appearance, Permission::Outgoing])
    );
}

#[test]
fn an_action_added_to_one_that_was_allowed_is_told_apart() {
    let data = tempdir().unwrap();
    let ask = |name: &str| {
        write(
            data.path(),
            &format!("permissions = [\"{name}\"]\n[reasons]\n\"{name}\" = \"m\"\n"),
        );
        let loader = open_plugin_loader(data.path()).unwrap();
        loader.get("demo").unwrap()
    };
    let before = Grant::of(&ask("messages.read"), &[]);
    let after = ask("messages");
    assert!(!before.exceeded_by(&after, Permission::MessagesRead));
    assert!(before.exceeded_by(&after, Permission::MessagesKeep));
}

#[test]
fn installing_or_removing_a_plugin_forgets_what_was_accepted_of_its_name() {
    let (data, manifest) = installed();
    let grants = Grants::new(&data.path().join("plugins"));
    let loader = open_plugin_loader(data.path()).unwrap();

    loader.accept(&manifest, &[]).unwrap();
    assert!(dexcli::uninstall_plugin(data.path(), "demo").unwrap());
    assert_eq!(grants.get("demo"), None);

    // Left behind by a folder that was deleted by hand.
    loader.accept(&manifest, &[]).unwrap();
    let source = tempdir().unwrap();
    write(source.path(), ASKING);
    dexcli::install_plugin(data.path(), &source.path().join("plugins").join("demo")).unwrap();
    assert_eq!(grants.get("demo"), None);
}

#[test]
fn a_name_in_another_case_forgets_the_same_grant() {
    let (data, manifest) = installed();
    let loader = open_plugin_loader(data.path()).unwrap();
    loader.accept(&manifest, &[]).unwrap();
    Grants::new(&data.path().join("plugins"))
        .set("DEMO", None)
        .unwrap();
    assert_eq!(held(data.path()), None);
}

#[test]
fn accepting_keeps_the_switches_changed_meanwhile() {
    let (data, manifest) = installed();
    let asking = open_plugin_loader(data.path()).unwrap();
    open_plugin_loader(data.path())
        .unwrap()
        .disable("demo")
        .unwrap();
    let other = PluginManifest {
        name: "other".into(),
        ..manifest
    };
    asking.accept(&other, &[]).unwrap();
    let states = data.path().join("plugins").join("plugin-state.json");
    let states = std::fs::read_to_string(states).unwrap();
    assert!(states.contains("\"demo\": false"), "{states}");
}

#[test]
fn an_unreadable_file_of_grants_accepts_nothing() {
    let (data, manifest) = installed();
    let loader = open_plugin_loader(data.path()).unwrap();
    loader.accept(&manifest, &[]).unwrap();
    std::fs::write(data.path().join("plugins").join("plugin-grants.json"), "{").unwrap();
    assert_eq!(held(data.path()), None);
}

/// What is asked on the terminal, and what the answers make of it.
fn asked(manifest: &PluginManifest, answers: &str) -> (Option<Vec<Permission>>, String) {
    let mut out = Vec::new();
    let refused = ask_consent(manifest, None, &mut answers.as_bytes(), &mut out).unwrap();
    (refused, String::from_utf8(out).unwrap())
}

#[test]
fn only_a_yes_accepts() {
    let (_data, manifest) = installed();
    for answers in ["", "n\n", "y\n", "y\nn\n", "y\nsure\n"] {
        assert_eq!(asked(&manifest, answers).0, None, "{answers:?}");
    }
    assert_eq!(asked(&manifest, "y\ny\n").0, Some(Vec::new()));
    assert_eq!(
        asked(&manifest, "n\nYES\n").0,
        Some(vec![Permission::Storage])
    );
}

#[test]
fn a_critical_permission_is_asked_by_itself() {
    let data = tempdir().unwrap();
    write(
        data.path(),
        "permissions = [\"outgoing\"]\n[reasons]\noutgoing = \"o\"\n",
    );
    let loader = open_plugin_loader(data.path()).unwrap();
    let manifest = loader.get("demo").unwrap();

    let (refused, said) = asked(&manifest, "n\ny\n");
    assert_eq!(refused, None);
    assert!(said.contains("\"outgoing\" is critical"), "{said}");
    assert!(!said.contains("Accept 'demo'"), "{said}");
    assert_eq!(asked(&manifest, "y\ny\n").0, Some(Vec::new()));
}

#[test]
fn taking_one_back_leaves_no_more_than_can_be_used() {
    use Permission::{Appearance, Messages, MessagesKeep, MessagesRead};
    let after = |held: &[Permission], taken| {
        let mut held = held.to_vec();
        permission::take_back(&mut held, taken);
        held
    };
    assert_eq!(
        after(&[Messages, Appearance], MessagesKeep),
        [Appearance, MessagesRead]
    );
    assert_eq!(after(&[Messages], MessagesRead), []);
    assert_eq!(after(&[MessagesRead, MessagesKeep], MessagesRead), []);
    assert_eq!(after(&[Messages, Appearance], Messages), [Appearance]);
    let mut held = vec![MessagesKeep, Appearance];
    permission::prune(&mut held);
    assert_eq!(held, [Appearance]);
}

#[test]
fn a_switch_turned_off_stays_off_when_more_is_allowed() {
    let (data, manifest) = installed();
    let loader = open_plugin_loader(data.path()).unwrap();
    loader.allow("demo", Grant::of(&manifest, &[])).unwrap();
    assert!(loader.is_enabled("demo"));
    loader.disable("demo").unwrap();
    loader.allow("demo", Grant::of(&manifest, &[])).unwrap();
    assert!(!loader.is_enabled("demo"));
}
