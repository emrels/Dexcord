//! Replacing an installed plugin with another version, and going back.

use dexcli::{install_plugin, open_plugin_loader, prepare_rollback, prepare_update, PendingUpdate};
use dexplugin::grant::{Grant, Grants};
use dexplugin::permission::Permission;
use dexplugin::record::InstallRecords;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// A folder holding the script plugin `fresh` at `version`, with `extra` in its
/// manifest and `code` as what it does.
fn source(version: &str, extra: &str, code: &str) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let manifest = format!(
        "name = \"fresh\"\nversion = \"{version}\"\ndescription = \"Test\"\n\
         main = \"main.js\"\n{extra}"
    );
    std::fs::write(folder.path().join("dexcord-plugin.toml"), manifest).unwrap();
    std::fs::write(
        folder.path().join("main.js"),
        format!("export default () => {{ {code} }};"),
    )
    .unwrap();
    folder
}

const STORAGE: &str = "permissions = [\"storage\"]\n[reasons]\nstorage = \"To test\"\n";
const BOTH: &str = "permissions = [\"storage\", \"appearance\"]\n\
                    [reasons]\nstorage = \"To test\"\nappearance = \"To test\"\n";

/// Install `from` and accept all it asks for.
fn installed(data: &Path, from: &TempDir) -> PathBuf {
    let manifest = install_plugin(data, from.path()).unwrap();
    open_plugin_loader(data)
        .unwrap()
        .accept(&manifest, &[])
        .unwrap();
    data.join("plugins").join("fresh")
}

fn granted(data: &Path) -> Grant {
    Grants::new(&data.join("plugins")).get("fresh").unwrap()
}

fn read(file: PathBuf) -> String {
    std::fs::read_to_string(file).unwrap()
}

fn version(data: &Path) -> String {
    InstallRecords::new(data)
        .load("fresh")
        .unwrap()
        .unwrap()
        .version
}

/// A version from another folder that the user says is the installed plugin:
/// it is not signed, so nothing else shows it.
fn vouched(data: &Path, from: &Path) -> PendingUpdate {
    let mut update = prepare_update(data, from).unwrap().unwrap();
    assert!(update.may_be_another());
    update.is_the_same();
    update
}

#[test]
fn an_update_replaces_the_files_and_keeps_what_was_stored() {
    let data = tempfile::tempdir().unwrap();
    let old = source("1.0.0", STORAGE, "1;");
    std::fs::write(old.path().join("extra.js"), "export const a = 1;").unwrap();
    let folder = installed(data.path(), &old);
    std::fs::write(folder.join("storage.json"), "{\"kept\":1}").unwrap();

    let new = source("1.1.0", STORAGE, "2;");
    std::fs::write(new.path().join("other.js"), "export const b = 2;").unwrap();
    let update = vouched(data.path(), new.path());
    assert_eq!(update.replaced_version(), "1.0.0");
    assert_eq!(update.manifest().version, "1.1.0");
    // Nothing changes before it is applied.
    assert!(folder.join("extra.js").is_file());
    update.apply(None).unwrap();

    assert!(read(folder.join("main.js")).contains("2;"));
    assert!(folder.join("other.js").is_file());
    assert!(!folder.join("extra.js").exists());
    assert_eq!(read(folder.join("storage.json")), "{\"kept\":1}");
    assert_eq!(version(data.path()), "1.1.0");
    let record = InstallRecords::new(data.path()).load("fresh").unwrap();
    let manifest = open_plugin_loader(data.path())
        .unwrap()
        .get("fresh")
        .unwrap();
    assert!(!record.unwrap().changed(&folder, &manifest));
    assert!(open_plugin_loader(data.path())
        .unwrap()
        .accepted("fresh")
        .is_some());
    let staged = data.path().join("plugin-staging");
    assert_eq!(std::fs::read_dir(staged).unwrap().count(), 0);
}

#[test]
fn what_is_installed_is_not_installed_again() {
    let data = tempfile::tempdir().unwrap();
    let from = source("1.0.0", STORAGE, "1;");
    let folder = installed(data.path(), &from);
    std::fs::write(folder.join("storage.json"), "{}").unwrap();
    assert!(prepare_update(data.path(), from.path()).unwrap().is_none());
}

#[test]
fn an_update_says_what_may_not_be_the_same_plugin() {
    let data = tempfile::tempdir().unwrap();
    let old = source(
        "2.0.0",
        "author = \"Ayla\"\nrepository = \"https://github.com/ayla/fresh\"\n",
        "1;",
    );
    let folder = installed(data.path(), &old);
    std::fs::write(folder.join("main.js"), "export default () => { mine; };").unwrap();

    let new = source("1.0.0", "author = \"Mallory\"\n", "2;");
    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();
    let said = update.warnings().join("\n");
    for part in [
        "installed from",
        "edited",
        "Its author was Ayla, and is now Mallory",
        "https://github.com/ayla/fresh, and is now not named",
        "older",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }

    // The same folder, one version up, has nothing to say.
    let data = tempfile::tempdir().unwrap();
    installed(data.path(), &old);
    let manifest = old.path().join("dexcord-plugin.toml");
    let next = read(manifest.clone()).replace("2.0.0", "2.0.1");
    std::fs::write(manifest, next).unwrap();
    let update = prepare_update(data.path(), old.path()).unwrap().unwrap();
    assert!(update.warnings().is_empty(), "{:?}", update.warnings());
}

#[test]
fn an_update_that_needs_more_waits_for_an_answer() {
    let data = tempfile::tempdir().unwrap();
    let folder = installed(data.path(), &source("1.0.0", STORAGE, "1;"));
    let new = source("1.1.0", BOTH, "2;");

    let update = vouched(data.path(), new.path());
    let refused = update.apply(None).unwrap_err().to_string();
    assert!(refused.contains("needs more"), "{refused}");
    assert!(read(folder.join("main.js")).contains("1;"));
    assert_eq!(version(data.path()), "1.0.0");
    assert_eq!(granted(data.path()).permissions, [Permission::Storage]);

    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();
    let answer = Grant::of(update.manifest(), &[]);
    update.apply(Some(answer.clone())).unwrap();
    assert!(read(folder.join("main.js")).contains("2;"));
    assert_eq!(granted(data.path()), answer);
}

#[test]
fn what_an_update_no_longer_asks_for_is_no_longer_allowed() {
    let data = tempfile::tempdir().unwrap();
    installed(data.path(), &source("1.0.0", BOTH, "1;"));
    let new = source("1.1.0", STORAGE, "2;");
    vouched(data.path(), new.path()).apply(None).unwrap();
    assert_eq!(granted(data.path()).permissions, [Permission::Storage]);

    // So going back asks again.
    let back = prepare_rollback(data.path(), "fresh").unwrap();
    assert!(granted(data.path()).narrow(back.manifest()).is_none());
    assert!(back.apply(None).is_err());
}

#[test]
fn a_rollback_brings_the_replaced_version_and_can_be_taken_back() {
    let data = tempfile::tempdir().unwrap();
    let old = source("1.0.0", STORAGE, "1;");
    let folder = installed(data.path(), &old);
    assert!(prepare_rollback(data.path(), "fresh").is_err());

    let new = source("1.1.0", STORAGE, "2;");
    vouched(data.path(), new.path()).apply(None).unwrap();
    std::fs::write(folder.join("storage.json"), "{\"later\":1}").unwrap();

    for (expected, code) in [("1.0.0", "1;"), ("1.1.0", "2;"), ("1.0.0", "1;")] {
        let back = prepare_rollback(data.path(), "fresh").unwrap();
        assert!(back.warnings().is_empty(), "{:?}", back.warnings());
        back.apply(None).unwrap();
        assert!(read(folder.join("main.js")).contains(code), "{expected}");
        assert_eq!(version(data.path()), expected);
        assert_eq!(read(folder.join("storage.json")), "{\"later\":1}");
    }
    // The record says where the version came from, not where it was kept.
    let record = InstallRecords::new(data.path()).load("fresh").unwrap();
    let from = std::path::absolute(old.path()).unwrap();
    assert_eq!(record.unwrap().source, from.display().to_string());

    assert!(dexcli::uninstall_plugin(data.path(), "fresh").unwrap());
    assert!(!data.path().join("plugin-previous").join("fresh").exists());
    for name in ["fresh", "..", "", "missing"] {
        assert!(prepare_rollback(data.path(), name).is_err(), "{name}");
    }
}

#[test]
fn a_packed_version_updates_as_its_folder_would() {
    let data = tempfile::tempdir().unwrap();
    let folder = installed(data.path(), &source("1.0.0", STORAGE, "1;"));
    let new = source("1.1.0", STORAGE, "2;");
    let out = tempfile::tempdir().unwrap();
    let archive = out.path().join("fresh.zip");
    dexcli::pack_plugin(new.path(), Some(&archive), None).unwrap();

    let update = prepare_update(data.path(), &archive).unwrap().unwrap();
    update.apply(None).unwrap();
    assert!(read(folder.join("main.js")).contains("2;"));
    let record = InstallRecords::new(data.path()).load("fresh").unwrap();
    assert!(record.unwrap().source.ends_with("fresh.zip"));
}

#[test]
fn only_an_installed_plugin_is_updated() {
    let data = tempfile::tempdir().unwrap();
    let from = source("1.0.0", STORAGE, "1;");
    let missing = prepare_update(data.path(), from.path()).err().unwrap();
    assert!(missing.to_string().contains("not installed"), "{missing}");
    assert!(!data.path().join("plugins").join("fresh").exists());
}

#[test]
fn an_update_that_fails_leaves_the_installed_version() {
    let data = tempfile::tempdir().unwrap();
    let folder = installed(data.path(), &source("1.0.0", STORAGE, "1;"));
    std::fs::write(folder.join("storage.json"), "{}").unwrap();
    let new = source("1.1.0", STORAGE, "2;");
    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();

    // The record cannot be written.
    let record = data.path().join("plugin-records").join("fresh.json");
    let mut permissions = std::fs::metadata(&record).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&record, permissions.clone()).unwrap();
    assert!(update.apply(None).is_err());
    permissions.set_readonly(false);
    std::fs::set_permissions(&record, permissions).unwrap();

    assert!(read(folder.join("main.js")).contains("1;"));
    assert!(folder.join("storage.json").is_file());
    assert_eq!(version(data.path()), "1.0.0");
}

/// What is said when `from` replaces the installed plugin and the user types
/// `typed`.
fn conversation(data: &Path, from: &TempDir, typed: &str) -> String {
    let loader = open_plugin_loader(data).unwrap();
    let update = prepare_update(data, from.path()).unwrap().unwrap();
    let mut out = Vec::new();
    dexcli::replace_plugin(&loader, update, &mut typed.as_bytes(), &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn the_user_is_asked_before_anything_changes() {
    let data = tempfile::tempdir().unwrap();
    let folder = installed(data.path(), &source("1.0.0", STORAGE, "1;"));
    let new = source("1.1.0", BOTH, "2;");
    let old_code = || read(folder.join("main.js")).contains("1;");

    // It comes from another folder: a no, or nothing typed, ends it there.
    for typed in ["", "n\n"] {
        let said = conversation(data.path(), &new, typed);
        assert!(said.contains("'fresh' 1.0.0 -> 1.1.0"), "{said}");
        assert!(said.contains("Replace it? [y/N] Nothing changed"), "{said}");
        assert!(old_code());
    }
    // Yes to replacing it and to its being the same, no to what it asks for.
    let said = conversation(data.path(), &new, "y\ny\nn\n");
    assert!(
        said.contains("Needs more:  appearance") && said.contains("the installed version stays"),
        "{said}"
    );
    assert!(old_code());
    assert_eq!(granted(data.path()).permissions, [Permission::Storage]);

    let said = conversation(data.path(), &new, "y\ny\ny\n");
    assert!(said.contains("Plugin 'fresh' is now v1.1.0"), "{said}");
    assert!(!old_code());
    assert_eq!(
        granted(data.path()).permissions,
        [Permission::Storage, Permission::Appearance]
    );
}

#[test]
fn a_new_optional_permission_stays_off_until_allowed() {
    let data = tempfile::tempdir().unwrap();
    installed(data.path(), &source("1.0.0", STORAGE, "1;"));
    let optional = "permissions = [\"storage\"]\noptional_permissions = [\"appearance\"]\n\
                    [reasons]\nstorage = \"To test\"\nappearance = \"To test\"\n";
    let said = conversation(data.path(), &source("1.1.0", optional, "2;"), "y\ny\n");
    assert!(
        said.contains("Off until you allow them: appearance"),
        "{said}"
    );
    assert_eq!(granted(data.path()).permissions, [Permission::Storage]);
}

#[test]
fn a_plugin_never_accepted_is_asked_about_after_an_update() {
    let data = tempfile::tempdir().unwrap();
    install_plugin(data.path(), source("1.0.0", STORAGE, "1;").path()).unwrap();
    let said = conversation(data.path(), &source("1.1.0", STORAGE, "2;"), "y\ny\ny\n");
    assert!(said.contains("Accepted: plugin 'fresh' is on"), "{said}");
    assert_eq!(granted(data.path()).permissions, [Permission::Storage]);
}

/// Replace the installed plugin with `from`, which needs no answer.
fn updated(data: &Path, from: &TempDir) {
    let update = prepare_update(data, from.path()).unwrap().unwrap();
    update.apply(None).unwrap();
}

fn kept_code(data: &Path) -> String {
    read(data.join("plugin-previous/fresh/files/main.js"))
}

#[test]
fn a_file_held_open_stops_an_update_and_nothing_moves() {
    use std::os::windows::fs::OpenOptionsExt;

    let data = tempfile::tempdir().unwrap();
    let folder = installed(data.path(), &source("1.0.0", STORAGE, "1;"));
    let second = source("1.1.0", STORAGE, "2;");
    std::fs::create_dir(second.path().join("lib")).unwrap();
    std::fs::write(second.path().join("lib/a.js"), "export const a = 1;").unwrap();
    updated(data.path(), &second);

    let update = prepare_update(data.path(), source("1.2.0", STORAGE, "3;").path());
    let update = update.unwrap().unwrap();
    // Others may read it, not move it: its folder cannot be renamed.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(folder.join("lib/a.js"))
        .unwrap();
    assert!(update.apply(None).is_err());
    drop(held);

    assert!(read(folder.join("main.js")).contains("2;"));
    assert!(folder.join("lib/a.js").is_file());
    assert!(folder.join("dexcord-plugin.toml").is_file());
    assert_eq!(version(data.path()), "1.1.0");
    assert!(kept_code(data.path()).contains("1;"));
}

#[test]
fn a_broken_plugin_does_not_take_the_place_of_the_kept_one() {
    let data = tempfile::tempdir().unwrap();
    let folder = installed(data.path(), &source("1.0.0", STORAGE, "1;"));
    updated(data.path(), &source("1.1.0", STORAGE, "2;"));
    // As a process that ended midway would leave it.
    std::fs::remove_file(folder.join("dexcord-plugin.toml")).unwrap();

    let third = source("1.2.0", STORAGE, "3;");
    let update = prepare_update(data.path(), third.path()).unwrap().unwrap();
    update.apply(None).unwrap();
    assert!(read(folder.join("main.js")).contains("3;"));
    assert!(kept_code(data.path()).contains("1;"));
}

#[test]
fn the_users_own_files_come_back_with_a_rollback() {
    let data = tempfile::tempdir().unwrap();
    let old = source("1.0.0", STORAGE, "1;");
    let folder = installed(data.path(), &old);
    std::fs::write(folder.join("jsconfig.json"), "{}").unwrap();
    // They are not a change to the plugin.
    assert!(prepare_update(data.path(), old.path()).unwrap().is_none());

    updated(data.path(), &source("1.1.0", STORAGE, "2;"));
    assert!(!folder.join("jsconfig.json").exists());
    let back = prepare_rollback(data.path(), "fresh").unwrap();
    back.apply(None).unwrap();
    assert!(folder.join("jsconfig.json").is_file());
}

#[test]
fn a_rollback_over_edited_files_is_confirmed() {
    let data = tempfile::tempdir().unwrap();
    let folder = installed(data.path(), &source("1.0.0", STORAGE, "1;"));
    updated(data.path(), &source("1.1.0", STORAGE, "2;"));
    std::fs::write(folder.join("main.js"), "export default () => { mine; };").unwrap();

    let loader = open_plugin_loader(data.path()).unwrap();
    let back = prepare_rollback(data.path(), "fresh").unwrap();
    let mut out = Vec::new();
    dexcli::replace_plugin(&loader, back, &mut "n\n".as_bytes(), &mut out).unwrap();
    let said = String::from_utf8(out).unwrap();
    assert!(
        said.contains("edited") && said.contains("Nothing changed"),
        "{said}"
    );
    assert!(read(folder.join("main.js")).contains("mine"));
}

#[test]
fn a_linked_plugin_folder_is_left_alone() {
    let data = tempfile::tempdir().unwrap();
    let elsewhere = source("1.0.0", STORAGE, "1;");
    let plugins = data.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(plugins.join("fresh"))
        .arg(elsewhere.path())
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");

    let new = source("1.1.0", STORAGE, "2;");
    let refused = prepare_update(data.path(), new.path()).err().unwrap();
    assert!(refused.to_string().contains("is a link"), "{refused}");
    assert!(prepare_rollback(data.path(), "fresh").is_err());
    assert!(read(elsewhere.path().join("main.js")).contains("1;"));
    // Removing it removes the link, not what it leads to.
    assert!(dexcli::uninstall_plugin(data.path(), "fresh").unwrap());
    assert!(elsewhere.path().join("main.js").is_file());
}

#[test]
fn no_plugin_has_a_folder_in_the_place_of_what_it_stores() {
    let data = tempfile::tempdir().unwrap();
    let from = source("1.0.0", STORAGE, "1;");
    for name in ["storage.json", "Storage.TMP"] {
        std::fs::create_dir(from.path().join(name)).unwrap();
        std::fs::write(from.path().join(name).join("x.js"), "export const x = 1;").unwrap();
    }
    let folder = installed(data.path(), &from);
    assert!(!folder.join("storage.json").exists());
    assert!(!folder.join("Storage.TMP").exists());
}
