//! A plugin's name does not make it the one that had the name before: what it
//! held goes only to the same plugin, or where the user says so.

use dexcli::{
    install_plugin, open_plugin_loader, pack_plugin, prepare_rollback, prepare_update,
    replace_plugin, set_aside_folder, uninstall_plugin,
};
use dexplugin::grant::{Grant, Grants};
use dexplugin::package::generate_key;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const MINE: &str = "{\"mine\":1}";

/// A folder holding the script plugin `named` at `version`, which asks to
/// store.
fn source(version: &str) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let manifest = format!(
        "name = \"named\"\nversion = \"{version}\"\ndescription = \"Test\"\n\
         main = \"main.js\"\npermissions = [\"storage\"]\n[reasons]\nstorage = \"To test\"\n"
    );
    std::fs::write(folder.path().join("dexcord-plugin.toml"), manifest).unwrap();
    std::fs::write(folder.path().join("main.js"), "export default () => {};").unwrap();
    folder
}

fn settings(data: &Path) -> PathBuf {
    data.join("plugin-settings").join("named.json")
}

fn storage(data: &Path) -> PathBuf {
    data.join("plugins").join("named").join("storage.json")
}

fn granted(data: &Path) -> Option<Grant> {
    Grants::new(&data.join("plugins")).get("named")
}

/// Install `from`, accept it, and give it settings and stored data.
fn used(data: &Path, from: &Path) {
    let manifest = install_plugin(data, from).unwrap();
    let loader = open_plugin_loader(data).unwrap();
    loader.accept(&manifest, &[]).unwrap();
    std::fs::create_dir_all(settings(data).parent().unwrap()).unwrap();
    std::fs::write(settings(data), MINE).unwrap();
    std::fs::write(storage(data), MINE).unwrap();
}

fn read(file: PathBuf) -> String {
    std::fs::read_to_string(file).unwrap()
}

/// What was set aside under `part` of the folder the installed plugin names.
fn aside(data: &Path, part: &str) -> String {
    let folder = set_aside_folder(data, "named").unwrap();
    read(folder.join(part))
}

#[test]
fn the_settings_of_an_uninstalled_plugin_wait_for_it_alone() {
    let data = tempfile::tempdir().unwrap();
    let mine = source("1.0.0");
    used(data.path(), mine.path());
    assert!(uninstall_plugin(data.path(), "named").unwrap());

    // The same one again finds them.
    install_plugin(data.path(), mine.path()).unwrap();
    assert_eq!(read(settings(data.path())), MINE);
    assert!(set_aside_folder(data.path(), "named").is_none());
    assert!(uninstall_plugin(data.path(), "named").unwrap());

    // Another of its name does not.
    install_plugin(data.path(), source("1.0.0").path()).unwrap();
    assert!(!settings(data.path()).exists());
    assert_eq!(aside(data.path(), "settings/named.json"), MINE);
    assert!(granted(data.path()).is_none());

    // And what was set aside goes with the plugin.
    assert!(uninstall_plugin(data.path(), "named").unwrap());
    assert!(!data.path().join("plugin-set-aside").join("named").exists());
}

#[test]
fn settings_nothing_is_known_of_are_set_aside() {
    let data = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(settings(data.path()).parent().unwrap()).unwrap();
    std::fs::write(settings(data.path()), MINE).unwrap();
    install_plugin(data.path(), source("1.0.0").path()).unwrap();
    assert!(!settings(data.path()).exists());
    assert_eq!(aside(data.path(), "settings/named.json"), MINE);
}

#[test]
fn an_update_that_may_be_another_plugin_takes_nothing_over() {
    let data = tempfile::tempdir().unwrap();
    used(data.path(), source("1.0.0").path());
    let new = source("1.1.0");
    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();
    assert!(update.may_be_another() && !update.keeps_holdings());
    update.apply(None).unwrap();

    assert!(!settings(data.path()).exists());
    assert!(!storage(data.path()).exists());
    assert!(granted(data.path()).is_none());
    assert_eq!(aside(data.path(), "storage/storage.json"), MINE);

    // Going back gives the old one what was its own, and it not the new one's.
    std::fs::write(storage(data.path()), "{\"theirs\":1}").unwrap();
    let back = prepare_rollback(data.path(), "named").unwrap();
    assert!(!back.may_be_another() && !back.keeps_holdings());
    back.apply(None).unwrap();
    assert_eq!(read(storage(data.path())), MINE);
    assert_eq!(read(settings(data.path())), MINE);
    assert_eq!(aside(data.path(), "storage/storage.json"), "{\"theirs\":1}");

    // And the same the other way round.
    let forth = prepare_rollback(data.path(), "named").unwrap();
    forth.apply(None).unwrap();
    assert_eq!(read(storage(data.path())), "{\"theirs\":1}");
    assert!(!settings(data.path()).exists());
    assert_eq!(aside(data.path(), "storage/storage.json"), MINE);
}

#[test]
fn a_signing_key_tells_a_plugin_apart_wherever_it_comes_from() {
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("a.key");
    generate_key(&key).unwrap();
    let packed = |version: &str, key: Option<&Path>| {
        let zip = dir.path().join(format!("{version}.zip"));
        pack_plugin(source(version).path(), Some(&zip), key).unwrap();
        zip
    };
    used(data.path(), &packed("1.0.0", Some(&key)));

    let update = prepare_update(data.path(), &packed("1.1.0", Some(&key)));
    let update = update.unwrap().unwrap();
    assert!(!update.may_be_another());
    update.apply(None).unwrap();
    assert_eq!(read(storage(data.path())), MINE);
    assert!(granted(data.path()).is_some());

    let unsigned = prepare_update(data.path(), &packed("1.2.0", None));
    assert!(unsigned.unwrap().unwrap().may_be_another());
}

#[test]
fn the_user_is_asked_whether_it_is_the_same_plugin() {
    let data = tempfile::tempdir().unwrap();
    used(data.path(), source("1.0.0").path());
    let loader = open_plugin_loader(data.path()).unwrap();
    let new = source("1.1.0");
    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();
    let mut out = Vec::new();
    // Yes to replacing it, nothing typed to its being the same, yes to what it
    // asks for.
    replace_plugin(&loader, update, &mut "y\n\ny\n".as_bytes(), &mut out).unwrap();
    let said = String::from_utf8(out).unwrap();
    assert!(said.contains("It may be another plugin."), "{said}");
    assert!(said.contains("It has none of the settings"), "{said}");
    assert!(!storage(data.path()).exists());
    assert!(!settings(data.path()).exists());
    assert!(granted(data.path()).is_some());
}

#[test]
fn an_update_that_fails_puts_back_what_it_had_set_aside() {
    let data = tempfile::tempdir().unwrap();
    used(data.path(), source("1.0.0").path());
    let new = source("1.1.0");
    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();

    // The record cannot be written.
    let record = data.path().join("plugin-records").join("named.json");
    let mut permissions = std::fs::metadata(&record).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&record, permissions.clone()).unwrap();
    assert!(update.apply(None).is_err());
    permissions.set_readonly(false);
    std::fs::set_permissions(&record, permissions).unwrap();

    assert_eq!(read(storage(data.path())), MINE);
    assert_eq!(read(settings(data.path())), MINE);
    assert!(granted(data.path()).is_some());
}

#[test]
fn a_version_kept_from_before_does_not_take_over_a_strangers() {
    let data = tempfile::tempdir().unwrap();
    used(data.path(), source("1.0.0").path());
    let theirs = source("1.1.0");
    let update = prepare_update(data.path(), theirs.path()).unwrap().unwrap();
    update.apply(None).unwrap();
    std::fs::write(storage(data.path()), "{\"theirs\":1}").unwrap();

    // Theirs breaks, so its next version does not take the place of mine as
    // the one to go back to.
    let folder = data.path().join("plugins").join("named");
    std::fs::remove_file(folder.join("main.js")).unwrap();
    let next = "export default () => { next; };";
    std::fs::write(theirs.path().join("main.js"), next).unwrap();
    let update = prepare_update(data.path(), theirs.path()).unwrap().unwrap();
    assert!(update.keeps_holdings());
    update.apply(None).unwrap();

    let back = prepare_rollback(data.path(), "named").unwrap();
    assert!(!back.keeps_holdings());
    back.apply(None).unwrap();
    assert!(!storage(data.path()).exists());
    assert!(granted(data.path()).is_none());
}
