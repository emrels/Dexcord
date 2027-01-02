//! Plugin changes reach a running proxy, and helpers do not outlive it.

use crate::dexcli_plugins::accept;
use dexcli::{open_plugin_loader, plugin_stamp, tie_to_this_process};
use dexproxy::PluginProxyInterceptor;
use std::os::windows::io::AsRawHandle;
use std::sync::Arc;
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
        (plugin.join("main.js"), "a"),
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

/// Whether `interceptor` comes to run `wanted` plugins.
async fn runs(interceptor: &PluginProxyInterceptor, wanted: usize) -> bool {
    for _ in 0..100 {
        if interceptor.plugin_names().len() == wanted {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_watched_interceptor_follows_accepting_and_switches() {
    let data = tempdir().unwrap();
    let interceptor = Arc::new(PluginProxyInterceptor::new());
    let watcher = tokio::spawn(dexcli::watch_plugins(
        data.path().to_path_buf(),
        plugin_stamp(data.path()),
        interceptor.clone(),
    ));

    let dir = data.path().join("plugins").join("live");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.js"), "export default () => {};").unwrap();
    std::fs::write(
        dir.join("dexcord-plugin.toml"),
        "name = \"live\"\nversion = \"0.1.0\"\ndescription = \"Test\"\n\
         main = \"main.js\"\npermissions = [\"messages.read\"]\n\
         [reasons]\n\"messages.read\" = \"Test\"\n",
    )
    .unwrap();
    // Long enough for the watcher to have applied the install.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(interceptor.plugin_names().is_empty(), "not accepted yet");
    accept(data.path(), "live");
    assert!(runs(&interceptor, 1).await, "accepted plugin not started");

    let loader = open_plugin_loader(data.path()).unwrap();
    loader.disable("live").unwrap();
    assert!(runs(&interceptor, 0).await, "disabled plugin still running");
    accept(data.path(), "live");
    assert!(
        runs(&interceptor, 1).await,
        "accepting again switches it on"
    );
    let loader = open_plugin_loader(data.path()).unwrap();
    loader.revoke("live").unwrap();
    assert!(runs(&interceptor, 0).await, "revoked plugin still running");
    watcher.abort();
}

#[test]
fn what_a_tied_process_opens_outlives_the_guard() {
    // It waits until it is tied before it opens anything, as Windows does for
    // a browser: with a start of its own.
    let open = "Start-Sleep 2; (Start-Process ping -ArgumentList '-n','60','127.0.0.1' \
                -WindowStyle Hidden -PassThru).Id; Start-Sleep 60";
    let mut child = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", open])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let guard = tie_to_this_process(child.as_raw_handle()).unwrap();

    let mut opened = String::new();
    let stdout = child.stdout.take().unwrap();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(stdout), &mut opened).unwrap();
    let opened: u32 = opened.trim().parse().unwrap();
    drop(guard);
    child.wait().unwrap();
    std::thread::sleep(Duration::from_millis(500));

    // Ends it, which only a running one can be.
    let ended = std::process::Command::new("taskkill")
        .args(["/F", "/PID", &opened.to_string()])
        .output()
        .unwrap();
    assert!(ended.status.success(), "ended with the guard");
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
