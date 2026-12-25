//! Plugin changes reach a running proxy, and helpers do not outlive it.

use dexcli::{plugin_stamp, tie_to_this_process};
use std::os::windows::io::AsRawHandle;
use std::time::{Duration, Instant};
use tempfile::tempdir;

#[test]
fn every_kind_of_plugin_change_shows_in_the_stamp() {
    let data = tempdir().unwrap();
    let plugin = data.path().join("plugins").join("demo");
    let settings = data.path().join("plugin-settings");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::create_dir_all(&settings).unwrap();
    let mut seen = vec![plugin_stamp(data.path())];

    for (path, content) in [
        (plugin.join("plugin.wasm"), "a"),
        (data.path().join("plugins").join("plugin-state.json"), "{}"),
        (settings.join("demo.json"), "{}"),
        (settings.join("demo.json"), "{ }"),
    ] {
        std::fs::write(path, content).unwrap();
        let stamp = plugin_stamp(data.path());
        assert!(!seen.contains(&stamp));
        seen.push(stamp);
    }
}

#[test]
fn a_tied_process_ends_with_its_guard() {
    let mut child = std::process::Command::new("ping")
        .args(["-n", "60", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();

    let guard = tie_to_this_process(child.as_raw_handle()).unwrap();
    assert!(child.try_wait().unwrap().is_none());
    drop(guard);

    let asked = Instant::now();
    while child.try_wait().unwrap().is_none() {
        assert!(asked.elapsed() < Duration::from_secs(10), "still running");
        std::thread::sleep(Duration::from_millis(20));
    }
}
