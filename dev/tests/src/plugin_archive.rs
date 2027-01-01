//! A plugin as one `.zip`: what goes into it, and what a stranger's archive
//! cannot do.

use dexcli::{install_plugin, pack_plugin};
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";
const MANIFEST: &str = "name = \"demo\"\nversion = \"1.2.0\"\ndescription = \"d\"\n\
     main = \"main.js\"\napi = 2\npermissions = []\n";

fn write(folder: &Path, name: &str, content: &[u8]) {
    let file = folder.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, content).unwrap();
}

/// An archive holding `entries`, in a folder of its own.
fn archive(entries: &[(&str, &[u8])]) -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("demo.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, content) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(content).unwrap();
    }
    zip.finish().unwrap();
    (folder, path)
}

/// Every file under `dir`, by its path there.
fn files(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_dir() {
            found.extend(files(&entry.path()).iter().map(|f| format!("{name}/{f}")));
        } else {
            found.push(name);
        }
    }
    found.sort();
    found
}

/// Why installing `entries` under a data directory fails, having checked that
/// nothing is left of it.
fn refused(entries: &[(&str, &[u8])]) -> String {
    let (_folder, path) = archive(entries);
    let data = tempfile::tempdir().unwrap();
    let inner = data.path().join("data");
    let why = install_plugin(&inner, &path).unwrap_err().to_string();
    assert_eq!(files(data.path()), Vec::<String>::new(), "{why}");
    why
}

#[test]
fn a_packed_plugin_installs_as_its_folder_would() {
    let source = tempfile::tempdir().unwrap();
    let manifest = format!("{MANIFEST}icon = \"icon.png\"\n");
    write(source.path(), "dexcord-plugin.toml", manifest.as_bytes());
    for (name, content) in [
        (
            "main.js",
            &b"import \"./lib/a.js\"; export default () => {};"[..],
        ),
        ("lib/a.js", b"export default 1;"),
        ("icon.png", PNG),
        ("README.md", b"Read me"),
        ("LICENSE", b"GPL"),
        // None of these is part of the plugin.
        ("tsconfig.json", b"{}"),
        (".env", b"SECRET=1"),
        (".git/config", b"x"),
        ("node_modules/x.js", b"x"),
        ("storage.json", b"{}"),
    ] {
        write(source.path(), name, content);
    }
    let out = tempfile::tempdir().unwrap();
    let zip = out.path().join("shared.zip");
    assert_eq!(pack_plugin(source.path(), Some(&zip), None).unwrap(), zip);
    // What is there is not written over.
    assert!(pack_plugin(source.path(), Some(&zip), None).is_err());

    let data = tempfile::tempdir().unwrap();
    let installed = install_plugin(data.path(), &zip).unwrap();
    assert_eq!(installed.version, "1.2.0");
    assert_eq!(
        files(&data.path().join("plugins").join("demo")),
        [
            "LICENSE",
            "README.md",
            "dexcord-plugin.toml",
            "icon.png",
            "lib/a.js",
            "main.js"
        ]
    );
    assert!(files(&data.path().join("plugin-staging")).is_empty());
}

#[test]
fn an_archive_cannot_write_outside_its_folder() {
    for name in [
        "../main.js",
        "lib/../../main.js",
        "/main.js",
        "C:/main.js",
        "lib\\..\\..\\main.js",
        "lib//main.js",
        "con.js",
        "lib./a.js",
        "a.js:stream.js",
    ] {
        let why = refused(&[("dexcord-plugin.toml", MANIFEST.as_bytes()), (name, b"x")]);
        assert!(why.contains("no plugin may have"), "{name}: {why}");
    }
}

#[test]
fn an_archive_is_held_to_its_limits() {
    let manifest = ("dexcord-plugin.toml", MANIFEST.as_bytes());
    let main = ("main.js", &b"export default () => {};"[..]);

    let why = refused(&[manifest, main, ("Main.js", b"x")]);
    assert!(why.contains("twice"), "{why}");

    // Little to send, much to unpack.
    let zeros = vec![0; 33 * 1024 * 1024];
    let why = refused(&[manifest, main, ("big.js", &zeros)]);
    assert!(why.contains("MiB"), "{why}");

    let why = refused(&[manifest, main, ("big.js", &zeros[..3 * 1024 * 1024])]);
    assert!(why.contains("MiB"), "{why}");

    let names: Vec<String> = (0..600).map(|i| format!("{i}.txt")).collect();
    let many: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
    assert!(refused(&many).contains("more than 512"));

    let why = refused(&[("demo/dexcord-plugin.toml", MANIFEST.as_bytes()), main]);
    assert!(why.contains("at its top"), "{why}");

    let data = tempfile::tempdir().unwrap();
    let (folder, _) = archive(&[]);
    write(folder.path(), "not.zip", b"not an archive");
    assert!(install_plugin(data.path(), &folder.path().join("not.zip")).is_err());
}

#[test]
fn what_no_plugin_is_made_of_is_left_out_of_an_archive() {
    let (_folder, path) = archive(&[
        ("dexcord-plugin.toml", MANIFEST.as_bytes()),
        ("main.js", b"export default () => {};"),
        (".git/config", b"x"),
        ("node_modules/x.js", b"x"),
        ("notes.txt", b"x"),
        ("evil.dll", b"x"),
        ("storage.json", b"{\"a\":1}"),
        ("lib/dexcord-plugin.toml", b"x"),
    ]);
    let data = tempfile::tempdir().unwrap();
    install_plugin(data.path(), &path).unwrap();
    assert_eq!(
        files(&data.path().join("plugins").join("demo")),
        ["dexcord-plugin.toml", "main.js"]
    );
}

#[test]
fn an_icon_and_a_readme_are_what_they_say() {
    let folder = tempfile::tempdir().unwrap();
    let manifest = format!("{MANIFEST}icon = \"icon.png\"\n");
    write(folder.path(), "dexcord-plugin.toml", manifest.as_bytes());
    write(folder.path(), "main.js", b"export default () => {};");
    let why = |folder: &Path| {
        let data = tempfile::tempdir().unwrap();
        install_plugin(data.path(), folder).unwrap_err().to_string()
    };
    assert!(why(folder.path()).contains("icon.png"));
    write(folder.path(), "icon.png", b"GIF89a");
    assert!(why(folder.path()).contains("not a PNG"));
    write(folder.path(), "icon.png", PNG);
    write(folder.path(), "README.md", &vec![b'a'; 257 * 1024]);
    assert!(why(folder.path()).contains("README.md is over"));

    for icon in ["../icon.png", "a/icon.png", "icon.exe"] {
        let manifest = format!("{MANIFEST}icon = \"{icon}\"\n");
        write(folder.path(), "dexcord-plugin.toml", manifest.as_bytes());
        assert!(why(folder.path()).contains("`icon`"), "{icon}");
    }
}

#[test]
fn a_manifest_is_read_only_up_to_a_size() {
    let long = format!("{MANIFEST}# {}\n", "x".repeat(64 * 1024));
    let why = refused(&[("dexcord-plugin.toml", long.as_bytes()), ("main.js", b"x")]);
    assert!(why.contains("over 64 KiB"), "{why}");
}

#[test]
fn an_archive_of_windows_powershell_names_installs() {
    let (_folder, path) = archive(&[
        ("dexcord-plugin.toml", MANIFEST.as_bytes()),
        ("main.js", b"export default () => {};"),
        ("lib\\a.js", b"export default 1;"),
    ]);
    let data = tempfile::tempdir().unwrap();
    install_plugin(data.path(), &path).unwrap();
    assert_eq!(
        files(&data.path().join("plugins").join("demo")),
        ["dexcord-plugin.toml", "lib/a.js", "main.js"]
    );
    // As one with `/` it is the same file.
    let why = refused(&[
        ("dexcord-plugin.toml", MANIFEST.as_bytes()),
        ("lib\\a.js", b"x"),
        ("lib/a.js", b"y"),
    ]);
    assert!(why.contains("twice"), "{why}");
}

#[test]
fn an_archive_with_one_name_twice_is_refused() {
    let (folder, path) = archive(&[
        ("dexcord-plugin.toml", MANIFEST.as_bytes()),
        ("main.js", b"first"),
        ("mein.js", b"second"),
    ]);
    // No writer makes such an archive: rename the second entry in its bytes.
    let mut bytes = std::fs::read(&path).unwrap();
    let mut renamed = 0;
    for at in 0..bytes.len() - 7 {
        if &bytes[at..at + 7] == b"mein.js" {
            bytes[at..at + 7].copy_from_slice(b"main.js");
            renamed += 1;
        }
    }
    assert_eq!(renamed, 2, "the entry's own header and the list");
    let twice = folder.path().join("twice.zip");
    std::fs::write(&twice, bytes).unwrap();
    let data = tempfile::tempdir().unwrap();
    let why = install_plugin(data.path(), &twice).unwrap_err().to_string();
    assert!(why.contains("twice"), "{why}");
}

#[test]
fn a_link_is_not_shared() {
    let secret = tempfile::tempdir().unwrap();
    write(secret.path(), "key.txt", b"private");
    for name in ["README.md", "LICENSE", "icon.png", "main.js"] {
        let folder = tempfile::tempdir().unwrap();
        let manifest = format!("{MANIFEST}icon = \"icon.png\"\n");
        write(folder.path(), "dexcord-plugin.toml", manifest.as_bytes());
        write(folder.path(), "main.js", b"export default () => {};");
        write(folder.path(), "icon.png", PNG);
        let link = folder.path().join(name);
        if link.exists() {
            std::fs::remove_file(&link).unwrap();
        }
        // Windows lets only some accounts make links.
        if let Err(e) = std::os::windows::fs::symlink_file(secret.path().join("key.txt"), &link) {
            eprintln!("not checked, no right to make a link: {e}");
            return;
        }
        let out = tempfile::tempdir().unwrap();
        let zip = out.path().join("shared.zip");
        assert!(
            pack_plugin(folder.path(), Some(&zip), None).is_err(),
            "{name}"
        );
        assert!(!zip.exists(), "{name}");
    }
}

#[test]
fn main_is_the_file_of_that_very_name() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "main.js", b"export default () => {};");
    write(folder.path(), "types.d.ts", b"export {};");
    let why = |main: &str| {
        let manifest = MANIFEST.replace("main.js", main);
        write(folder.path(), "dexcord-plugin.toml", manifest.as_bytes());
        let data = tempfile::tempdir().unwrap();
        install_plugin(data.path(), folder.path())
            .unwrap_err()
            .to_string()
    };
    assert!(why("Main.js").contains("matched exactly"));
    assert!(why("types.d.ts").contains("`main`"));
}
