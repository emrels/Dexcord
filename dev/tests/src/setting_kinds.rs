//! Settings that are a choice, a bounded number or a list of entries: what a
//! manifest may declare, how the user changes them and what is shown of them.

use dexcli::{info_lines, open_plugin_loader};
use dexplugin::fields::{setting_fields, FieldKind};
use dexplugin::loader::PluginLoader;
use serde_json::{json, Value};
use std::path::Path;
use tempfile::{tempdir, TempDir};

const SETTINGS: &str = r#"
[settings.count]
type = "integer"
min = 1
max = 5
default = 3

[settings.mode]
type = "choice"
options = ["all", "mentions"]
default = "all"

[settings.rules]
type = "list"
fields = { from = "string", to = "string", times = "number", on = "boolean" }
"#;

fn install(data: &Path, settings: &str) {
    let folder = data.join("plugins").join("demo");
    std::fs::create_dir_all(&folder).unwrap();
    let toml = format!(
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n{settings}"
    );
    std::fs::write(folder.join("dexcord-plugin.toml"), toml).unwrap();
    std::fs::write(folder.join("main.js"), "export default () => {};").unwrap();
}

fn installed() -> (TempDir, PluginLoader) {
    let data = tempdir().unwrap();
    install(data.path(), SETTINGS);
    let loader = open_plugin_loader(data.path()).unwrap();
    (data, loader)
}

fn rules(loader: &PluginLoader) -> Value {
    serde_json::from_str(&loader.runtime_settings("demo")["rules"]).unwrap()
}

fn parts(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| part.to_string()).collect()
}

fn entry(from: &str) -> Vec<String> {
    parts(&[&format!("from={from}"), "to=x", "times=2", "on=true"])
}

#[test]
fn a_manifest_declares_choices_bounds_and_lists() {
    let (_data, loader) = installed();
    let manifest = loader.get("demo").unwrap();
    let values = json!({ "count": 3, "mode": "mentions", "rules": [] });
    let kinds: Vec<_> = setting_fields(&manifest, &values)
        .into_iter()
        .map(|field| field.kind)
        .collect();
    let number = FieldKind::Number {
        value: 3,
        min: 1,
        max: 5,
    };
    let choice = FieldKind::Choice {
        options: vec![json!("all"), json!("mentions")],
        selected: 1,
    };
    assert_eq!(kinds, [number, choice, FieldKind::List(Vec::new())]);
    assert_eq!(rules(&loader), json!([]));
}

#[test]
fn a_badly_declared_setting_is_refused() {
    let long = "x".repeat(101);
    let many: Vec<String> = (0..26).map(|n| format!("\"{n}\"")).collect();
    let fields: Vec<String> = (0..9).map(|n| format!("f{n} = \"string\"")).collect();
    let bad = [
        "type = \"choice\"\ndefault = \"a\"".to_string(),
        "type = \"choice\"\noptions = []\ndefault = \"a\"".to_string(),
        "type = \"choice\"\noptions = [\"a\", \"a\"]\ndefault = \"a\"".to_string(),
        "type = \"choice\"\noptions = [\"a\"]\ndefault = \"b\"".to_string(),
        "type = \"choice\"\noptions = [\"a\"]".to_string(),
        "type = \"choice\"\noptions = [\"a\\u001b\"]\ndefault = \"a\\u001b\"".to_string(),
        format!("type = \"choice\"\noptions = [\"{long}\"]\ndefault = \"{long}\""),
        format!(
            "type = \"choice\"\noptions = [{}]\ndefault = \"0\"",
            many.join(",")
        ),
        "type = \"string\"\noptions = [\"a\"]\ndefault = \"a\"".to_string(),
        "type = \"string\"\nmin = 1\ndefault = \"a\"".to_string(),
        "type = \"number\"\nmin = 2\nmax = 1\ndefault = 1".to_string(),
        "type = \"number\"\nmin = 2\ndefault = 1".to_string(),
        "type = \"number\"\nmax = inf\ndefault = 1".to_string(),
        "type = \"integer\"\nmin = 0.5\ndefault = 1".to_string(),
        "type = \"integer\"\ndefault = 1.5".to_string(),
        "type = \"list\"".to_string(),
        "type = \"list\"\nfields = {}".to_string(),
        "type = \"list\"\nfields = { a = \"list\" }".to_string(),
        "type = \"list\"\nfields = { \"a b\" = \"string\" }".to_string(),
        format!("type = \"list\"\nfields = {{ {} }}", fields.join(", ")),
        "type = \"list\"\nfields = { a = \"string\" }\ndefault = [{ b = \"c\" }]".to_string(),
    ];
    for setting in bad {
        let data = tempdir().unwrap();
        install(data.path(), &format!("[settings.x]\n{setting}\n"));
        let loader = open_plugin_loader(data.path()).unwrap();
        assert!(loader.get("demo").is_none(), "{setting}");
    }
}

#[test]
fn a_value_has_to_be_one_the_setting_allows() {
    let (_data, loader) = installed();
    loader.set_setting_text("demo", "mode", "mentions").unwrap();
    loader.set_setting_text("demo", "count", "5").unwrap();
    for (key, value) in [
        ("mode", "none"),
        ("count", "6"),
        ("count", "1.5"),
        ("rules", "[{}]"),
    ] {
        let refused = loader.set_setting_text("demo", key, value);
        assert!(refused.is_err(), "{key} = {value}");
    }
    assert_eq!(loader.runtime_settings("demo")["mode"], "mentions");
    assert_eq!(loader.runtime_settings("demo")["count"], "5");
}

#[test]
fn a_bounded_number_refuses_what_is_outside() {
    let data = tempdir().unwrap();
    let setting = "[settings.size]\ntype = \"number\"\nmin = 0.5\nmax = 2\ndefault = 1\n";
    install(data.path(), setting);
    let loader = open_plugin_loader(data.path()).unwrap();
    loader.set_setting_text("demo", "size", "1.5").unwrap();
    assert!(loader.set_setting_text("demo", "size", "0.4").is_err());
    assert!(loader.set_setting_text("demo", "size", "2.1").is_err());
    assert_eq!(loader.runtime_settings("demo")["size"], "1.5");
}

#[test]
fn a_list_starts_from_the_entries_the_manifest_gives() {
    let data = tempdir().unwrap();
    let setting = "[settings.rules]\ntype = \"list\"\nfields = { from = \"string\" }\n\
                   default = [{ from = \"a\" }, { from = \"b\" }]\n";
    install(data.path(), setting);
    let loader = open_plugin_loader(data.path()).unwrap();
    loader.remove_setting_entry("demo", "rules", 1).unwrap();
    loader
        .add_setting_entry("demo", "rules", &parts(&["from=c"]))
        .unwrap();
    assert_eq!(rules(&loader), json!([{ "from": "b" }, { "from": "c" }]));

    // A default is held to what the user is held to, and its texts to what
    // every text of a manifest is.
    let many = vec!["{ from = \"a\" }"; 101].join(", ");
    for default in [many.as_str(), "{ from = \"a\\u001b\" }"] {
        let data = tempdir().unwrap();
        let setting = format!(
            "[settings.rules]\ntype = \"list\"\nfields = {{ from = \"string\" }}\n\
             default = [{default}]\n"
        );
        install(data.path(), &setting);
        let loader = open_plugin_loader(data.path()).unwrap();
        assert!(loader.get("demo").is_none(), "{default}");
    }
}

#[test]
fn a_list_declared_in_a_schema_is_changed_the_same_way() {
    let data = tempdir().unwrap();
    let schema = r#"
[settings_schema]
type = "object"
[settings_schema.properties.rules]
type = "array"
[settings_schema.properties.rules.items]
type = "object"
[settings_schema.properties.rules.items.properties.from]
type = "string"
"#;
    install(data.path(), schema);
    let loader = open_plugin_loader(data.path()).unwrap();
    loader
        .add_setting_entry("demo", "rules", &parts(&["from=a"]))
        .unwrap();
    assert_eq!(rules(&loader), json!([{ "from": "a" }]));
    let fields = loader.setting_fields("demo");
    assert_eq!(
        fields[0].kind,
        FieldKind::List(vec![json!({ "from": "a" })])
    );
}

#[test]
fn a_list_is_filled_and_emptied_an_entry_at_a_time() {
    let (data, loader) = installed();
    loader
        .add_setting_entry("demo", "rules", &entry("a b=c"))
        .unwrap();
    loader
        .add_setting_entry("demo", "rules", &entry("2"))
        .unwrap();
    // Read anew, as a running Dexcord does.
    let loader = open_plugin_loader(data.path()).unwrap();
    assert_eq!(
        rules(&loader),
        json!([
            { "from": "a b=c", "to": "x", "times": 2, "on": true },
            { "from": "2", "to": "x", "times": 2, "on": true },
        ])
    );

    for bad in [
        vec!["from=a"],
        vec!["from"],
        vec!["other=1", "from=a", "to=b", "times=1", "on=true"],
        vec!["from=a", "from=a", "to=b", "times=1", "on=true"],
        vec!["from=a", "to=b", "times=one", "on=true"],
        vec!["from=a", "to=b", "times=1", "on=1"],
    ] {
        let refused = loader.add_setting_entry("demo", "rules", &parts(&bad));
        assert!(refused.is_err(), "{bad:?}");
    }
    assert!(loader.add_setting_entry("demo", "mode", &[]).is_err());
    assert!(loader.remove_setting_entry("demo", "rules", 0).is_err());
    assert!(loader.remove_setting_entry("demo", "rules", 3).is_err());

    loader.remove_setting_entry("demo", "rules", 1).unwrap();
    assert_eq!(rules(&loader)[0]["from"], "2");
    assert_eq!(rules(&loader).as_array().unwrap().len(), 1);
}

#[test]
fn a_list_holds_no_more_than_a_hundred_entries() {
    let (_data, loader) = installed();
    for n in 0..100 {
        loader
            .add_setting_entry("demo", "rules", &entry(&n.to_string()))
            .unwrap();
    }
    let refused = loader.add_setting_entry("demo", "rules", &entry("more"));
    assert!(refused.is_err());
    assert_eq!(rules(&loader).as_array().unwrap().len(), 100);
}

#[test]
fn entries_that_no_longer_fit_are_not_written_over() {
    let (data, loader) = installed();
    loader
        .add_setting_entry("demo", "rules", &entry("kept"))
        .unwrap();
    let changed = SETTINGS.replace("on = \"boolean\"", "on = \"string\"");
    install(data.path(), &changed);
    let loader = open_plugin_loader(data.path()).unwrap();
    assert_eq!(rules(&loader), json!([]));

    // Changing another setting leaves them stored.
    loader.set_setting_text("demo", "count", "2").unwrap();
    let refused = loader.add_setting_entry("demo", "rules", &entry("new"));
    assert!(refused.unwrap_err().to_string().contains("no longer fit"));
    assert!(loader.remove_setting_entry("demo", "rules", 1).is_err());
    // Back to the version that wrote them, they are there.
    install(data.path(), SETTINGS);
    let loader = open_plugin_loader(data.path()).unwrap();
    assert_eq!(rules(&loader)[0]["from"], "kept");

    // Giving the list whole is how the user lets go of them.
    install(data.path(), &changed);
    let loader = open_plugin_loader(data.path()).unwrap();
    loader.set_setting_text("demo", "rules", "[]").unwrap();
    loader
        .add_setting_entry("demo", "rules", &entry("new"))
        .unwrap();
}

#[test]
fn info_numbers_the_entries_and_lists_the_options() {
    let (data, loader) = installed();
    loader
        .add_setting_entry("demo", "rules", &entry("a"))
        .unwrap();
    let lines = info_lines(&loader, data.path(), "demo").unwrap().unwrap();
    for expected in [
        "Setting:     mode = all (mode; one of all, mentions)",
        "Setting:     rules: a list of 1 (rules)",
    ] {
        assert!(lines.iter().any(|line| line == expected), "{lines:#?}");
    }
    let first = |line: &String| line.trim_start().starts_with("1. {\"from\":\"a\"");
    assert!(lines.iter().any(first), "{lines:#?}");
}

#[tokio::test]
#[ignore = "needs the built engine, see dev/build-js.ps1"]
async fn script_reads_a_list_as_entries() {
    use dexplugin::runtime::PluginRuntime;
    const READ: &str = r#"export default (dx) => {
        const rules = dx.settings.get("rules");
        const got = [
            Array.isArray(rules), rules.length, rules[0].from, typeof rules[0].times,
            rules[0].on, dx.settings.get("mode"), dx.settings.get("count") + 1,
        ].join(",");
        if (got !== "true,1,a,number,true,all,4") throw new Error(got);
    };"#;
    let (_data, loader) = installed();
    loader
        .add_setting_entry("demo", "rules", &entry("a"))
        .unwrap();
    let mut plugin = loader.get_loaded("demo").unwrap();
    plugin.code = READ.as_bytes().to_vec();
    PluginRuntime::new()
        .unwrap()
        .instantiate_with_settings(&plugin, loader.runtime_settings("demo"))
        .await
        .expect("reads them");
}
