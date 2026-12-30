//! A plugin of several files: what its script can import, and what counts as
//! part of it.

use dexcli::{install_plugin, open_plugin_loader, plugin_stamp};
use dexplugin::manifest::{LoadedPlugin, PluginManifest};
use dexplugin::package::{is_file_name, modules, script_files, MAX_SOURCE_FILES};
use dexplugin::record::content_hash;
use dexplugin::runtime::PluginRuntime;
use std::path::Path;
use tempfile::TempDir;

/// A folder holding `files`, with the manifest of a script plugin of `main`.
fn folder(main: &str, files: &[(&str, &str)]) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let manifest = format!(
        "name = \"demo\"\nversion = \"0.1.0\"\ndescription = \"d\"\nmain = \"{main}\"\n\
         api = 2\npermissions = []\n"
    );
    write(folder.path(), "dexcord-plugin.toml", &manifest);
    for (name, content) in files {
        write(folder.path(), name, content);
    }
    folder
}

fn write(folder: &Path, name: &str, content: &str) {
    let file = folder.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, content).unwrap();
}

/// Start the plugin in `folder`, or say why it does not.
async fn start(folder: &Path) -> Result<(), String> {
    let manifest = PluginManifest::load_from_dir(folder).unwrap();
    let main = manifest.main.clone().unwrap();
    let plugin = LoadedPlugin {
        code: std::fs::read(folder.join(main)).unwrap(),
        modules: modules(folder, &manifest).unwrap(),
        manifest,
        path: folder.to_path_buf(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let runtime = PluginRuntime::new().unwrap();
    match runtime.instantiate(&plugin).await {
        Ok(_) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_imports_its_other_files() {
    let folder = folder(
        "main.ts",
        &[
            (
                "main.ts",
                "import { greet } from \"./lib/greet.ts\";\n\
                 import type { Name } from \"./lib/names.ts\";\n\
                 export const own: Name = \"main\";\n\
                 export default () => { if (greet() !== \"hi main\") throw new Error(greet()); };",
            ),
            (
                "lib/greet.ts",
                "import { hi } from \"./words.js\";\nimport { own } from \"../main.ts\";\n\
                 export const greet = (): string => `${hi} ${own}`;",
            ),
            ("lib/words.js", "export const hi = \"hi\";"),
            ("lib/names.ts", "export type Name = string;"),
        ],
    );
    start(folder.path()).await.unwrap();
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_imports_nothing_but_its_own_files() {
    for name in [
        "dexcord",
        "std",
        "lib/util.ts",
        "./util",
        "./missing.ts",
        "../util.ts",
        "./lib/../../util.ts",
        "/util.ts",
        "./types.d.ts",
        "./node_modules/x.js",
        "./.hidden.js",
        "./data.json",
    ] {
        let main = format!("import x from \"{name}\";\nexport default () => {{}};");
        let folder = folder(
            "main.js",
            &[
                ("main.js", &main),
                ("util.ts", "export default 1;"),
                ("types.d.ts", "export default 1;"),
                ("node_modules/x.js", "export default 1;"),
                (".hidden.js", "export default 1;"),
                ("data.json", "{}"),
            ],
        );
        let why = start(folder.path()).await.unwrap_err();
        assert!(why.contains("own files"), "{name}: {why}");
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_is_told_which_file_is_wrong() {
    let folder = folder(
        "main.js",
        &[
            ("main.js", "export default () => {};"),
            ("lib/broken.ts", "enum Kind { One }"),
        ],
    );
    let why = start(folder.path()).await.unwrap_err();
    assert!(why.contains("lib/broken.ts: line 1"), "{why}");
}

#[test]
fn a_file_name_stays_in_the_folder() {
    for name in ["main.ts", "a b.js", "türkçe.ts", "console.js", "com.ts"] {
        assert!(is_file_name(name), "{name}");
    }
    for name in [
        "",
        ".",
        "..",
        ".env",
        "a/b",
        "a\\b",
        "c:x",
        "a.",
        "a ",
        "con",
        "CON.js",
        "nul .ts",
        "lpt1.txt",
        "a\u{202e}b.js",
        "a\nb",
    ] {
        assert!(!is_file_name(name), "{name:?}");
    }
}

#[test]
fn only_so_much_script_is_taken() {
    let many: Vec<String> = (0..=MAX_SOURCE_FILES).map(|i| format!("f{i}.js")).collect();
    let files: Vec<(&str, &str)> = many.iter().map(|name| (name.as_str(), "")).collect();
    assert!(script_files(folder("f0.js", &files).path()).is_err());
    assert!(script_files(folder("f0.js", &files[1..]).path()).is_ok());

    let big = "/".repeat(1024 * 1024 + 1);
    let folder = folder("a.js", &[("a.js", &big), ("b/c.js", &big)]);
    assert!(script_files(folder.path()).is_err());
}

#[test]
fn every_file_of_a_plugin_is_part_of_it() {
    let source = folder(
        "main.js",
        &[
            ("main.js", "import \"./lib/a.js\"; export default () => {};"),
            ("lib/a.js", "export default 1;"),
            ("node_modules/x.js", "export default 1;"),
            ("notes.txt", "mine"),
        ],
    );
    let manifest = PluginManifest::load_from_dir(source.path()).unwrap();
    let before = content_hash(source.path(), &manifest).unwrap();
    let data = tempfile::tempdir().unwrap();
    install_plugin(data.path(), source.path()).unwrap();
    let installed = data.path().join("plugins").join("demo");
    assert!(installed.join("lib").join("a.js").is_file());
    assert!(!installed.join("node_modules").exists());
    assert!(!installed.join("notes.txt").exists());
    assert_eq!(content_hash(&installed, &manifest).unwrap(), before);
    let loader = open_plugin_loader(data.path()).unwrap();
    let loaded = loader.get_loaded("demo").unwrap();
    assert_eq!(loaded.modules.keys().collect::<Vec<_>>(), ["lib/a.js"]);

    let stamp = plugin_stamp(data.path());
    write(&installed, "lib/a.js", "export default 22;");
    assert_ne!(plugin_stamp(data.path()), stamp);
    assert_ne!(content_hash(&installed, &manifest).unwrap(), before);
}

#[test]
fn a_plugin_of_any_name_is_watched() {
    let data = tempfile::tempdir().unwrap();
    let plugin = data.path().join("plugins").join("node_modules");
    write(&plugin, "main.js", "a");
    let before = plugin_stamp(data.path());
    write(&plugin, "main.js", "changed");
    assert_ne!(plugin_stamp(data.path()), before);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn the_most_a_plugin_may_hold_starts() {
    // Typed lines, as much of them as the limits let in.
    let line = |i: usize| format!("export const v{i}: {{ a: number }} = {{ a: {i} }};\n");
    let share = 2 * 1024 * 1024 / MAX_SOURCE_FILES - 1024;
    let mut body = String::new();
    for i in 0.. {
        if body.len() >= share {
            break;
        }
        body.push_str(&line(i));
    }
    let parts = MAX_SOURCE_FILES - 1;
    let imports: String = (0..parts)
        .map(|i| format!("import \"./p{i}.ts\";\n"))
        .collect();
    let main = format!("{imports}{body}export default () => {{}};\n");
    let names: Vec<String> = (0..parts).map(|i| format!("p{i}.ts")).collect();
    let mut files = vec![("main.ts", main.as_str())];
    files.extend(names.iter().map(|name| (name.as_str(), body.as_str())));
    let folder = folder("main.ts", &files);
    assert_eq!(script_files(folder.path()).unwrap().len(), MAX_SOURCE_FILES);
    start(folder.path()).await.unwrap();
}
