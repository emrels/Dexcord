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

    assert_eq!(names(&loader), ["alpha", "beta"]);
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
