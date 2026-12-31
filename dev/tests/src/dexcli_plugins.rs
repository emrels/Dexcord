//! The CLI must see plugins that are installed on disk.

use dexcli::{enabled_plugins, open_plugin_loader};
use std::path::Path;
use tempfile::tempdir;

fn install(data_dir: &Path, name: &str) {
    let dir = data_dir.join("plugins").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("dexcord-plugin.toml"),
        format!(
            "name = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"Test\"\n\
             capabilities = [\"gateway\"]\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("plugin.wasm"), b"").unwrap();
    accept(data_dir, name);
}

/// Accept everything the installed plugin `name` asks for.
pub(crate) fn accept(data_dir: &Path, name: &str) {
    let loader = open_plugin_loader(data_dir).unwrap();
    loader.accept(&loader.get(name).unwrap(), &[]).unwrap();
}

fn names(loader: &dexplugin::loader::PluginLoader) -> Vec<String> {
    enabled_plugins(loader)
        .into_iter()
        .map(|plugin| plugin.manifest.name)
        .collect()
}

#[test]
fn installed_plugins_are_loaded() {
    let data = tempdir().unwrap();
    install(data.path(), "beta");
    install(data.path(), "alpha");

    let loader = open_plugin_loader(data.path()).unwrap();

    // In the order they were accepted, not of their names.
    assert_eq!(names(&loader), ["beta", "alpha"]);
}

#[test]
fn disabled_plugin_stays_disabled_after_reopen() {
    let data = tempdir().unwrap();
    install(data.path(), "alpha");

    open_plugin_loader(data.path())
        .unwrap()
        .disable("alpha")
        .unwrap();
    let loader = open_plugin_loader(data.path()).unwrap();

    assert_eq!(loader.plugins().len(), 1);
    assert!(names(&loader).is_empty());
}

#[test]
fn proxy_ca_is_persisted_unless_configured() {
    let data = tempdir().unwrap();
    let mut proxy = dexcore::ProxyConfig::default();
    dexcli::persist_ca(&mut proxy, data.path());
    assert_eq!(proxy.ca_cert_path, Some(data.path().join("ca-cert.der")));
    assert_eq!(proxy.ca_key_path, Some(data.path().join("ca-key.der")));

    proxy.ca_cert_path = Some("mine.der".into());
    dexcli::persist_ca(&mut proxy, std::path::Path::new("elsewhere"));
    assert_eq!(proxy.ca_cert_path, Some("mine.der".into()));
}

#[test]
fn uninstalling_a_plugin_deletes_what_it_stored_and_nothing_else() {
    let data = tempfile::tempdir().unwrap();
    let plugins = data.path().join("plugins");
    let settings = data.path().join("plugin-settings");
    for dir in [&plugins.join("demo"), &plugins.join("other"), &settings] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(plugins.join("demo").join("storage.json"), "{}").unwrap();
    std::fs::write(settings.join("demo.json"), "{}").unwrap();

    for name in ["..", "", "../plugin-settings", "missing"] {
        assert!(
            !dexcli::uninstall_plugin(data.path(), name).unwrap(),
            "{name}"
        );
    }
    assert!(plugins.join("demo").is_dir() && settings.join("demo.json").exists());

    assert!(dexcli::uninstall_plugin(data.path(), "demo").unwrap());
    assert!(!plugins.join("demo").exists());
    assert!(plugins.join("other").is_dir() && settings.join("demo.json").exists());
}

#[test]
fn a_plugin_writing_its_storage_is_not_a_change_to_it() {
    let data = tempfile::tempdir().unwrap();
    let plugin = data.path().join("plugins").join("demo");
    let settings = data.path().join("plugin-settings");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(plugin.join("main.js"), "").unwrap();
    let before = dexcli::plugin_stamp(data.path());
    for file in ["storage.json", "storage.json.bak", "storage.tmp"] {
        std::fs::write(plugin.join(file), "{}").unwrap();
    }
    assert_eq!(dexcli::plugin_stamp(data.path()), before);

    // The settings of a plugin of that name are a change.
    std::fs::write(settings.join("storage.json"), "{}").unwrap();
    assert_ne!(dexcli::plugin_stamp(data.path()), before);
}

#[test]
fn a_new_plugin_is_complete_and_overwrites_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("my-plugin");
    assert_eq!(dexcli::new_plugin(&folder, false).unwrap(), "my-plugin");
    let manifest = dexplugin::manifest::PluginManifest::load_from_dir(&folder).unwrap();
    manifest.validate().unwrap();
    assert_eq!(manifest.name, "my-plugin");
    for file in ["main.js", "dexcord.d.ts", "jsconfig.json"] {
        assert!(folder.join(file).is_file(), "{file}");
    }

    std::fs::write(folder.join("main.js"), "mine").unwrap();
    assert!(dexcli::new_plugin(&folder, false).is_err());
    assert_eq!(
        std::fs::read_to_string(folder.join("main.js")).unwrap(),
        "mine"
    );
    for name in ["has space", "dot.ted", ".."] {
        assert!(
            dexcli::new_plugin(&dir.path().join(name), false).is_err(),
            "{name}"
        );
    }
}

#[test]
fn a_new_typescript_plugin_has_its_file_and_config() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("typed");
    dexcli::new_plugin(&folder, true).unwrap();
    let manifest = dexplugin::manifest::PluginManifest::load_from_dir(&folder).unwrap();
    assert_eq!(manifest.main.as_deref(), Some("main.ts"));
    for file in ["main.ts", "dexcord.d.ts", "tsconfig.json"] {
        assert!(folder.join(file).is_file(), "{file}");
    }
    assert!(!folder.join("main.js").exists());
}

#[test]
fn info_says_how_a_plugin_was_installed_and_uninstall_forgets() {
    use dexplugin::manifest::PluginManifest;
    use dexplugin::record::{InstallRecord, InstallRecords};

    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join("plugins").join("seen");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("dexcord-plugin.toml"),
        "name = \"seen\"\nversion = \"1.0.0\"\ndescription = \"Test\"\nmain = \"main.js\"\n",
    )
    .unwrap();
    std::fs::write(folder.join("main.js"), "export default () => {};").unwrap();
    let manifest = PluginManifest::load_from_dir(&folder).unwrap();
    let mut loaded = dexplugin::manifest::LoadedPlugin {
        manifest: manifest.clone(),
        path: folder.clone(),
        code: Vec::new(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let lines = || dexcli::install_lines(data.path(), &loaded).unwrap();
    let changed = || dexplugin::record::changed_since_install(data.path(), &loaded);
    assert_eq!(lines(), ["Installed:   not by Dexcord"]);
    // What Dexcord did not install has nothing to differ from.
    assert!(!changed());

    let records = InstallRecords::new(data.path());
    let mut record = InstallRecord::new(&folder, &folder, &manifest).unwrap();
    record.source = "somewhere".to_string();
    for (installed, day) in [
        (0, "1970-01-01"),
        (1_798_588_800, "2026-12-30"),
        (1_835_395_200 + 86_399, "2028-02-29"),
    ] {
        record.installed = installed;
        records.save("seen", &record).unwrap();
        assert_eq!(lines()[0], format!("Installed:   {day} from somewhere"));
        assert_eq!(lines()[1], "Changed:     no");
        assert!(!changed());
    }
    std::fs::write(folder.join("main.js"), "export default () => { 1; };").unwrap();
    assert!(lines()[1].starts_with("Changed:     yes"));
    assert!(changed());

    // Another plugin of the same name, loaded from elsewhere.
    loaded.path = data.path().join("builtin-plugins").join("seen");
    let elsewhere = dexcli::install_lines(data.path(), &loaded).unwrap();
    assert_eq!(elsewhere, ["Installed:   not by Dexcord"]);

    assert!(dexcli::uninstall_plugin(data.path(), "seen").unwrap());
    assert_eq!(records.load("seen").unwrap(), None);
}

/// A folder holding a script plugin called `fresh`, with `extra` in its
/// manifest.
fn source(extra: &str) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join("dexcord-plugin.toml"),
        format!("name = \"fresh\"\nversion = \"1.0.0\"\ndescription = \"Test\"\n{extra}"),
    )
    .unwrap();
    std::fs::write(folder.path().join("main.js"), "export default () => {};").unwrap();
    folder
}

#[test]
fn installing_copies_and_records_a_plugin() {
    use dexplugin::record::InstallRecords;

    let data = tempfile::tempdir().unwrap();
    let from = source(
        "main = \"main.js\"\npermissions = [\"storage\"]\n[reasons]\nstorage = \"To test\"\n",
    );
    let installed = dexcli::install_plugin(data.path(), from.path()).unwrap();
    assert_eq!(installed.name, "fresh");
    let folder = data.path().join("plugins").join("fresh");
    assert!(folder.join("main.js").is_file());
    let records = InstallRecords::new(data.path());
    let record = records.load("fresh").unwrap().unwrap();
    assert_eq!(record.permissions, installed.permissions);
    assert!(!record.changed(&folder, &installed));

    let again = dexcli::install_plugin(data.path(), from.path()).unwrap_err();
    assert!(again.to_string().contains("already installed"), "{again}");

    // A folder deleted by hand leaves its record behind.
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(!dexcli::uninstall_plugin(data.path(), "fresh").unwrap());
    assert_eq!(records.load("fresh").unwrap(), None);
}

#[test]
fn a_plugin_that_does_not_install_leaves_nothing() {
    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join("plugins").join("fresh");
    for extra in [
        "main = \"missing.js\"\n",
        "main = \"main.js\"\nmin_dexcord_version = \"99.0.0\"\n",
        "wasm_file = \"../../other.wasm\"\n",
    ] {
        let from = source(extra);
        assert!(
            dexcli::install_plugin(data.path(), from.path()).is_err(),
            "{extra}"
        );
        assert!(!folder.exists(), "{extra}");
    }

    // The record cannot be written: what was copied goes again.
    std::fs::write(data.path().join("plugin-records"), "in the way").unwrap();
    let from = source("main = \"main.js\"\n");
    assert!(dexcli::install_plugin(data.path(), from.path()).is_err());
    assert!(!folder.exists());
}
