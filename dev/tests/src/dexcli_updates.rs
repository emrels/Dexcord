//! Plugin update checks against a local stand-in for the GitHub API.

use dexcli::{check_updates, github_repository, UpdateStatus};
use dexplugin::manifest::PluginManifest;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Answers `/repos/me/<name>/releases/latest` and records the request lines.
async fn api() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let requests = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 2048];
            let read = stream.read(&mut buffer).await.unwrap();
            let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let line = request.lines().next().unwrap_or_default().to_string();
            let (status, body) = if line.contains("/me/newer/") {
                ("200 OK", r#"{"tag_name":"v1.2.0"}"#)
            } else if line.contains("/me/odd/") {
                ("200 OK", r#"{"tag_name":"nightly"}"#)
            } else if line.contains("/me/broken/") {
                ("500 Internal Server Error", "{}")
            } else {
                ("404 Not Found", "{}")
            };
            requests.lock().unwrap().push(line);
            let response = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    (base, seen)
}

fn plugin(name: &str, version: &str, repository: Option<&str>) -> PluginManifest {
    let repository = repository
        .map(|url| format!("repository = \"{url}\"\n"))
        .unwrap_or_default();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("dexcord-plugin.toml"),
        format!(
            "name = \"{name}\"\nversion = \"{version}\"\ndescription = \"Test\"\n\
             main = \"main.js\"\n{repository}"
        ),
    )
    .unwrap();
    PluginManifest::load_from_dir(dir.path()).unwrap()
}

#[tokio::test]
async fn each_plugin_is_compared_with_the_latest_release() {
    let (base, seen) = api().await;
    let repo = |name: &str| format!("https://github.com/me/{name}");
    let plugins = [
        plugin("old", "1.0.0", Some(&repo("newer"))),
        plugin("current", "1.2.0", Some(&repo("newer"))),
        plugin("tagless", "1.0.0", Some(&repo("odd"))),
        plugin("unreleased", "1.0.0", Some(&repo("empty"))),
        plugin("failing", "1.0.0", Some(&repo("broken"))),
        plugin("homeless", "1.0.0", None),
    ];

    let results = check_updates(&plugins, &base).await.unwrap();

    let status = |name: &str| results.iter().find(|r| r.0 == name).unwrap().1.clone();
    assert_eq!(
        status("old"),
        UpdateStatus::Available {
            latest: "1.2.0".parse().unwrap(),
            url: "https://github.com/me/newer/releases/latest".into(),
        }
    );
    assert_eq!(status("current"), UpdateStatus::UpToDate);
    assert_eq!(status("tagless"), UpdateStatus::NoRelease);
    assert_eq!(status("unreleased"), UpdateStatus::NoRelease);
    assert!(matches!(status("failing"), UpdateStatus::Failed(_)));
    assert_eq!(status("homeless"), UpdateStatus::NoRepository);
    // One request per repository.
    assert_eq!(seen.lock().unwrap().len(), 4);
}

#[test]
fn only_plain_github_repository_urls_are_asked_about() {
    assert_eq!(
        github_repository("https://github.com/emrels/Dexcord"),
        Some(("emrels", "Dexcord"))
    );
    assert_eq!(
        github_repository("https://github.com/a-b/c.d_e.git/"),
        Some(("a-b", "c.d_e"))
    );
    for url in [
        "http://github.com/a/b",
        "https://github.com.evil.example/a/b",
        "https://evil.example/https://github.com/a/b",
        "https://github.com/a",
        "https://github.com/a/..",
        "https://github.com/a/b/c",
        "https://github.com/a/b?x=1",
        "https://github.com//b",
    ] {
        assert_eq!(github_repository(url), None, "{url}");
    }
}
