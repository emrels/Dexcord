//! `plugin dev`: the installed copy follows the folder it is written in.

use dexcli::{install_plugin, open_plugin_loader, uninstall_plugin, PluginDev, Synced};
use std::path::{Path, PathBuf};

struct Author {
    data: tempfile::TempDir,
    folder: tempfile::TempDir,
}

impl Author {
    fn new() -> Self {
        let author = Self {
            data: tempfile::tempdir().unwrap(),
            folder: tempfile::tempdir().unwrap(),
        };
        author.manifest("");
        author.code("export default () => {};");
        author
    }

    fn manifest(&self, more: &str) {
        let toml = format!(
            "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nmain = \"main.js\"\n{more}"
        );
        std::fs::write(self.folder.path().join("dexcord-plugin.toml"), toml).unwrap();
    }

    fn code(&self, code: &str) {
        std::fs::write(self.folder.path().join("main.js"), code).unwrap();
    }

    fn installed(&self) -> PathBuf {
        self.data.path().join("plugins").join("demo")
    }

    fn installed_code(&self) -> String {
        std::fs::read_to_string(self.installed().join("main.js")).unwrap()
    }

    fn dev(&self) -> PluginDev {
        PluginDev::new(self.data.path(), self.folder.path()).unwrap()
    }

    fn runs(&self) -> bool {
        open_plugin_loader(self.data.path())
            .unwrap()
            .is_enabled("demo")
    }
}

/// Sync once with `answers` typed in, returning what was done and said.
async fn sync(dev: &mut PluginDev, answers: &str) -> (Synced, String) {
    let mut out = Vec::new();
    let synced = dev.sync(&mut answers.as_bytes(), &mut out).await.unwrap();
    (synced, String::from_utf8(out).unwrap())
}

#[test]
fn only_a_folder_can_be_worked_in() {
    let data = tempfile::tempdir().unwrap();
    assert!(PluginDev::new(data.path(), Path::new("no-such-folder")).is_err());
}

#[tokio::test]
async fn a_save_reaches_the_installed_copy_without_asking_again() {
    let author = Author::new();
    let mut dev = author.dev();

    let (synced, said) = sync(&mut dev, "y\n").await;
    assert_eq!(synced, Synced::Installed, "{said}");
    assert!(author.runs());
    assert_eq!(sync(&mut dev, "").await.0, Synced::Unchanged);

    author.code("export default () => { const a = 1; };");
    let (synced, said) = sync(&mut dev, "").await;
    assert_eq!(synced, Synced::Updated, "{said}");
    assert!(author.installed_code().contains("const a = 1"));
    assert!(author.runs());

    // A later run takes up where this one stopped.
    author.code("export default () => { const b = 2; };");
    assert_eq!(sync(&mut author.dev(), "").await.0, Synced::Updated);
}

#[tokio::test]
async fn more_permissions_are_asked_for_and_a_no_keeps_what_runs() {
    let author = Author::new();
    let mut dev = author.dev();
    sync(&mut dev, "y\n").await;

    author.manifest("permissions = [\"appearance\"]\n[reasons]\nappearance = \"a\"\n");
    author.code("export default () => { const more = 1; };");
    let (synced, said) = sync(&mut dev, "n\n").await;
    assert_eq!(synced, Synced::Declined, "{said}");
    assert!(said.contains("Needs more:  appearance"), "{said}");
    assert!(!author.installed_code().contains("more"));

    let (synced, said) = sync(&mut dev, "y\n").await;
    assert_eq!(synced, Synced::Updated, "{said}");
    assert!(author.installed_code().contains("more"));
    assert!(author.runs());
}

#[tokio::test]
async fn a_plugin_not_accepted_is_updated_but_does_not_run() {
    let author = Author::new();
    let mut dev = author.dev();
    sync(&mut dev, "n\n").await;

    author.code("export default () => { const a = 1; };");
    let (synced, said) = sync(&mut dev, "").await;
    assert_eq!(synced, Synced::Updated, "{said}");
    assert!(said.contains("plugin accept demo"), "{said}");
    assert!(!author.runs());
}

#[tokio::test]
async fn a_plugin_installed_from_elsewhere_is_left_alone() {
    let author = Author::new();
    let other = Author::new();
    other.code("export default () => { const theirs = 1; };");
    install_plugin(author.data.path(), other.folder.path()).unwrap();

    let mut out = Vec::new();
    let refused = author.dev().sync(&mut "".as_bytes(), &mut out).await;
    let why = refused.unwrap_err().to_string();
    assert!(why.contains("installed from elsewhere"), "{why}");
    assert!(author.installed_code().contains("theirs"));
}

#[tokio::test]
async fn a_folder_that_does_not_check_out_changes_nothing() {
    let author = Author::new();
    let mut dev = author.dev();
    sync(&mut dev, "y\n").await;

    author.manifest("permissions = [\"appearance\"]\n");
    let (synced, said) = sync(&mut dev, "").await;
    assert_eq!(synced, Synced::Broken, "{said}");
    assert!(said.contains("Problem: "), "{said}");
    assert!(author.runs());
}

#[tokio::test]
async fn what_stays_off_is_said() {
    let author = Author::new();
    let mut dev = author.dev();
    sync(&mut dev, "y\n").await;

    author.manifest("optional_permissions = [\"appearance\"]\n[reasons]\nappearance = \"a\"\n");
    author.code("export default () => { const optional = 1; };");
    let (synced, said) = sync(&mut dev, "").await;
    assert_eq!(synced, Synced::Updated, "{said}");
    assert!(
        said.contains("Off until you allow them: appearance"),
        "{said}"
    );

    open_plugin_loader(author.data.path())
        .unwrap()
        .revoke("demo")
        .unwrap();
    author.code("export default () => { const revoked = 1; };");
    let (synced, said) = sync(&mut dev, "").await;
    assert_eq!(synced, Synced::Updated, "{said}");
    assert!(said.contains("plugin accept demo"), "{said}");
}

#[tokio::test]
async fn a_warning_is_said_when_a_save_first_brings_it() {
    let author = Author::new();
    let mut dev = author.dev();
    sync(&mut dev, "y\n").await;

    author.code("export default () => {};\nfunction later(dx) { dx.style(1, 2); }");
    let (_, said) = sync(&mut dev, "").await;
    assert!(said.contains("seems to use appearance"), "{said}");
    let (_, said) = sync(&mut dev, "").await;
    assert!(!said.contains("Warning:"), "{said}");
}

#[tokio::test]
async fn settings_of_an_earlier_plugin_are_said_to_be_set_aside() {
    let author = Author::new();
    let other = Author::new();
    install_plugin(author.data.path(), other.folder.path()).unwrap();
    let settings = author.data.path().join("plugin-settings");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("demo.json"), "{}").unwrap();
    uninstall_plugin(author.data.path(), "demo").unwrap();

    let (synced, said) = sync(&mut author.dev(), "y\n").await;
    assert_eq!(synced, Synced::Installed, "{said}");
    assert!(said.contains("set aside in"), "{said}");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_dev_keeps_the_running_version_while_the_code_does_not_start() {
    let author = Author::new();
    let mut dev = author.dev();
    sync(&mut dev, "y\n").await;

    author.code("export default () => {");
    let (synced, said) = sync(&mut dev, "").await;
    assert_eq!(synced, Synced::Broken, "{said}");
    assert!(!author.installed_code().ends_with('{'));

    author.code("export default (dx) => { dx.log.info(\"hello from the save\"); };");
    let (synced, said) = sync(&mut dev, "").await;
    assert_eq!(synced, Synced::Updated, "{said}");
    assert!(said.contains("hello from the save"), "{said}");
}
