//! An author's signature: what it covers, and how an update signed otherwise is
//! told apart.

use dexcli::{install_plugin, pack_plugin, prepare_rollback, prepare_update};
use dexplugin::package::{fingerprint, generate_key, SIGNATURE_FILE};
use dexplugin::record::InstallRecords;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// A folder holding the script plugin `signed` at `version`.
fn source(version: &str) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let manifest = format!(
        "name = \"signed\"\nversion = \"{version}\"\ndescription = \"Test\"\nmain = \"main.js\"\n"
    );
    std::fs::write(folder.path().join("dexcord-plugin.toml"), manifest).unwrap();
    std::fs::write(folder.path().join("main.js"), "export default () => {};").unwrap();
    std::fs::write(folder.path().join("README.md"), "A plugin.").unwrap();
    folder
}

fn key(dir: &Path, name: &str) -> (PathBuf, String) {
    let path = dir.join(name);
    let made = generate_key(&path).unwrap();
    (path, made)
}

fn packed(dir: &Path, version: &str, key: Option<&Path>) -> PathBuf {
    let from = source(version);
    let zip = dir.join(format!("{version}-{}.zip", uuid::Uuid::new_v4()));
    pack_plugin(from.path(), Some(&zip), key).unwrap();
    zip
}

fn signer(data: &Path) -> Option<String> {
    let record = InstallRecords::new(data).load("signed").unwrap().unwrap();
    record.signer.map(|key| fingerprint(&key))
}

/// The warnings of replacing what is installed with `zip` that speak of a key.
fn of_the_key(data: &Path, zip: &Path) -> Vec<String> {
    let update = prepare_update(data, zip).unwrap().unwrap();
    let warnings = update.warnings().iter();
    warnings.filter(|w| w.contains("signed")).cloned().collect()
}

#[test]
fn a_new_key_is_written_once_and_named_by_its_fingerprint() {
    let dir = tempfile::tempdir().unwrap();
    let (path, first) = key(dir.path(), "a.key");
    assert_eq!(first.len(), 16);
    // A key that is there is never written over.
    let before = std::fs::read(&path).unwrap();
    assert!(generate_key(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_ne!(key(dir.path(), "b.key").1, first);
}

#[test]
fn a_signed_plugin_is_recorded_with_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let (path, made) = key(dir.path(), "a.key");
    install_plugin(data.path(), &packed(dir.path(), "1.0.0", Some(&path))).unwrap();
    assert_eq!(signer(data.path()), Some(made.clone()));

    let loader = dexcli::open_plugin_loader(data.path()).unwrap();
    let plugin = loader.get_loaded("signed").unwrap();
    let lines = dexcli::install_lines(data.path(), &plugin).unwrap();
    let expected = format!("Signed:      with the key {made}");
    assert!(lines.contains(&expected), "{lines:?}");
}

#[test]
fn an_update_signed_otherwise_is_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let (mine, made) = key(dir.path(), "a.key");
    let (theirs, other) = key(dir.path(), "b.key");
    install_plugin(data.path(), &packed(dir.path(), "1.0.0", Some(&mine))).unwrap();

    let same = packed(dir.path(), "1.1.0", Some(&mine));
    assert_eq!(of_the_key(data.path(), &same), Vec::<String>::new());

    let another = packed(dir.path(), "1.1.0", Some(&theirs));
    let said = of_the_key(data.path(), &another).join("\n");
    assert!(said.contains(&made) && said.contains(&other), "{said}");

    let unsigned = packed(dir.path(), "1.1.0", None);
    let said = of_the_key(data.path(), &unsigned).join("\n");
    assert!(
        said.contains(&made) && said.contains("is not signed"),
        "{said}"
    );

    // Signing a plugin for the first time is nothing to warn of.
    let fresh = tempfile::tempdir().unwrap();
    install_plugin(fresh.path(), &packed(dir.path(), "1.0.0", None)).unwrap();
    assert_eq!(signer(fresh.path()), None);
    assert_eq!(of_the_key(fresh.path(), &same), Vec::<String>::new());
}

#[test]
fn a_signature_that_does_not_fit_the_files_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let (path, made) = key(dir.path(), "a.key");

    // A folder with the signature of what it held.
    let folder = source("1.0.0");
    let zip = dir.path().join("first.zip");
    pack_plugin(folder.path(), Some(&zip), Some(&path)).unwrap();
    let unpacked = dir.path().join("unpacked");
    dexplugin::package::unpack(&zip, &unpacked).unwrap();
    let signature = std::fs::read_to_string(unpacked.join(SIGNATURE_FILE)).unwrap();

    for (file, content) in [
        ("main.js", "export default () => { 1; };"),
        ("README.md", "Another."),
        ("extra.js", "export const a = 1;"),
        (SIGNATURE_FILE, "key = \"00\"\nsignature = \"+1\"\n"),
        (SIGNATURE_FILE, "nothing"),
    ] {
        let held = std::fs::read(unpacked.join(file)).ok();
        std::fs::write(unpacked.join(file), content).unwrap();
        let refused = install_plugin(data.path(), &unpacked).unwrap_err();
        assert!(refused.to_string().contains("does not fit"), "{refused}");
        assert!(!data.path().join("plugins").join("signed").exists());
        let out = dir.path().join("no.zip");
        assert!(pack_plugin(&unpacked, Some(&out), None).is_err(), "{file}");
        assert!(!out.exists());
        match held {
            Some(held) => std::fs::write(unpacked.join(file), held).unwrap(),
            None => std::fs::remove_file(unpacked.join(file)).unwrap(),
        }
    }

    // Changed and signed again, it is whole.
    std::fs::write(unpacked.join("main.js"), "export default () => { 2; };").unwrap();
    let again = dir.path().join("again.zip");
    pack_plugin(&unpacked, Some(&again), Some(&path)).unwrap();
    install_plugin(data.path(), &again).unwrap();
    assert_eq!(signer(data.path()), Some(made));
    let held = std::fs::read_to_string(unpacked.join(SIGNATURE_FILE)).unwrap();
    assert_eq!(held, signature, "packing leaves the folder as it was");
}

#[test]
fn going_back_to_a_version_signed_otherwise_is_told_too() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let (mine, made) = key(dir.path(), "a.key");
    install_plugin(data.path(), &packed(dir.path(), "1.0.0", None)).unwrap();
    let signed = packed(dir.path(), "1.1.0", Some(&mine));
    let update = prepare_update(data.path(), &signed).unwrap().unwrap();
    update.apply(None).unwrap_or_else(|e| panic!("{e}"));

    let back = prepare_rollback(data.path(), "signed").unwrap();
    let said = back.warnings().join("\n");
    assert!(
        said.contains(&made) && said.contains("is not signed"),
        "{said}"
    );
}

#[test]
fn what_is_too_large_or_the_key_itself_is_not_taken() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let (path, _) = key(dir.path(), "a.key");
    let zip = packed(dir.path(), "1.0.0", Some(&path));
    let unpacked = dir.path().join("unpacked");
    dexplugin::package::unpack(&zip, &unpacked).unwrap();

    // A signature that fits, with more after it than one may hold.
    let signature = unpacked.join(SIGNATURE_FILE);
    let whole = std::fs::read_to_string(&signature).unwrap();
    std::fs::write(&signature, whole + &"# more\n".repeat(1000)).unwrap();
    let refused = install_plugin(data.path(), &unpacked).unwrap_err();
    assert!(refused.to_string().contains("too large"), "{refused}");

    // A key named like a script would go out with the plugin.
    let folder = source("1.0.0");
    let inside = folder.path().join("key.ts");
    std::fs::copy(&path, &inside).unwrap();
    let out = dir.path().join("no.zip");
    let refused = pack_plugin(folder.path(), Some(&out), Some(&inside)).unwrap_err();
    assert!(refused.to_string().contains("signing key"), "{refused}");
    assert!(!out.exists());
}

#[test]
fn an_update_with_a_broken_signature_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let (path, _) = key(dir.path(), "a.key");
    install_plugin(data.path(), &packed(dir.path(), "1.0.0", Some(&path))).unwrap();
    let unpacked = dir.path().join("unpacked");
    dexplugin::package::unpack(&packed(dir.path(), "1.1.0", Some(&path)), &unpacked).unwrap();
    std::fs::write(unpacked.join("README.md"), "Another.").unwrap();

    let refused = prepare_update(data.path(), &unpacked).err().unwrap();
    assert!(refused.to_string().contains("does not fit"), "{refused}");
}

#[tokio::test]
async fn check_says_who_signed_or_that_the_signature_is_broken() {
    let dir = tempfile::tempdir().unwrap();
    let (path, made) = key(dir.path(), "a.key");
    let zip = packed(dir.path(), "1.0.0", Some(&path));
    let unpacked = dir.path().join("unpacked");
    dexplugin::package::unpack(&zip, &unpacked).unwrap();

    let checked = dexcli::check_plugin(&unpacked).await;
    let expected = format!("Signed with the key {made}");
    assert!(checked.lines.contains(&expected), "{:?}", checked.lines);
    assert_eq!(checked.problems, 0, "{:?}", checked.lines);

    std::fs::write(unpacked.join("README.md"), "Another.").unwrap();
    let checked = dexcli::check_plugin(&unpacked).await;
    assert!(checked.problems > 0, "{:?}", checked.lines);
}
