//! Replacing an installed plugin with another version, and going back.

use dexcli::{install_plugin, open_plugin_loader, prepare_rollback, prepare_update};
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

#[test]
fn an_update_replaces_the_files_and_keeps_what_was_stored() {
    let data = tempfile::tempdir().unwrap();
    let old = source("1.0.0", STORAGE, "1;");
    std::fs::write(old.path().join("extra.js"), "export const a = 1;").unwrap();
    let folder = installed(data.path(), &old);
    std::fs::write(folder.join("storage.json"), "{\"kept\":1}").unwrap();

    let new = source("1.1.0", STORAGE, "2;");
    std::fs::write(new.path().join("other.js"), "export const b = 2;").unwrap();
    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();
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

    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();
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
    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();
    update.apply(None).unwrap();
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
    let update = prepare_update(data.path(), new.path()).unwrap().unwrap();
    update.apply(None).unwrap();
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
    dexcli::pack_plugin(new.path(), Some(&archive)).unwrap();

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
    dexcli::replace_plugin(&loader, update, true, &mut typed.as_bytes(), &mut out).unwrap();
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
    // Yes to replacing it, no to what it asks for.
    let said = conversation(data.path(), &new, "y\nn\n");
    assert!(
        said.contains("Needs more:  appearance") && said.contains("the installed version stays"),
        "{said}"
    );
    assert!(old_code());
    assert_eq!(granted(data.path()).permissions, [Permission::Storage]);

    let said = conversation(data.path(), &new, "y\ny\n");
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
    let said = conversation(data.path(), &source("1.1.0", optional, "2;"), "y\n");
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
    let said = conversation(data.path(), &source("1.1.0", STORAGE, "2;"), "y\ny\n");
    assert!(said.contains("Accepted: plugin 'fresh' is on"), "{said}");
    assert_eq!(granted(data.path()).permissions, [Permission::Storage]);
}
