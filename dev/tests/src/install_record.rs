//! Dexcord's own record of an installed plugin.

use dexplugin::capability::Permission;
use dexplugin::manifest::PluginManifest;
use dexplugin::record::{content_hash, InstallRecord, InstallRecords};
use std::path::Path;
use tempfile::tempdir;

fn write(folder: &Path, code: &str) -> PluginManifest {
    std::fs::write(
        folder.join("dexcord-plugin.toml"),
        "name = \"seen\"\nversion = \"1.2.0\"\ndescription = \"Test\"\n\
         main = \"main.js\"\npermissions = [\"messages\"]\n",
    )
    .unwrap();
    std::fs::write(folder.join("main.js"), code).unwrap();
    PluginManifest::load_from_dir(folder).unwrap()
}

#[test]
fn a_record_is_kept_and_removed() {
    let data = tempdir().unwrap();
    let folder = tempdir().unwrap();
    let manifest = write(folder.path(), "export default () => {};");
    let records = InstallRecords::new(data.path());
    assert_eq!(records.load("seen").unwrap(), None);

    let record = InstallRecord::new(folder.path(), folder.path(), &manifest).unwrap();
    assert_eq!(record.version, "1.2.0");
    assert_eq!(record.permissions, [Permission::Messages]);
    assert_eq!(record.hash.len(), 64);
    assert!(record.installed > 1_700_000_000);
    assert!(Path::new(&record.source).is_absolute());

    records.save("seen", &record).unwrap();
    assert_eq!(records.load("seen").unwrap(), Some(record));
    records.remove("seen").unwrap();
    records.remove("seen").unwrap();
    assert_eq!(records.load("seen").unwrap(), None);
}

#[test]
fn a_changed_plugin_is_told_apart() {
    let folder = tempdir().unwrap();
    let manifest = write(folder.path(), "export default () => {};");
    let record = InstallRecord::new(folder.path(), folder.path(), &manifest).unwrap();
    assert!(!record.changed(folder.path(), &manifest));

    // What a plugin stores changes nothing.
    std::fs::write(folder.path().join("storage.json"), "{}").unwrap();
    assert!(!record.changed(folder.path(), &manifest));

    let manifest = write(folder.path(), "export default () => { 1; };");
    assert!(record.changed(folder.path(), &manifest));

    std::fs::remove_file(folder.path().join("main.js")).unwrap();
    assert!(record.changed(folder.path(), &manifest));
    assert!(content_hash(folder.path(), &manifest).is_err());
}

#[test]
fn a_record_never_leaves_its_folder() {
    let data = tempdir().unwrap();
    let records = InstallRecords::new(data.path());
    for name in ["..", "../x", "a/b", ""] {
        assert!(records.load(name).is_err(), "{name}");
        assert!(records.remove(name).is_err(), "{name}");
    }
}
