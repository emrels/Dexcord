//! `plugin dev`: keeping the installed copy of a plugin in step with the folder
//! its author writes it in. A running Dexcord notices the copy change.

use crate::consent::{accept_plugin, ask_consent};
use crate::plugin_check::check_plugin;
use crate::plugin_install::{install_plugin, read};
use crate::plugin_update::prepare_update_from;
use crate::plugins::open_plugin_loader;
use crate::reload::folder_stamp;
use dexcore::{DexError, DexResult};
use dexplugin::grant::Grant;
use dexplugin::manifest::{printable, PluginManifest};
use dexplugin::record::InstallRecords;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How often the folder is looked at.
const INTERVAL: Duration = Duration::from_millis(500);

/// What [`PluginDev::sync`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Synced {
    /// The plugin was not installed and now is.
    Installed,
    /// The installed copy was replaced with what is in the folder.
    Updated,
    /// The installed copy already holds what is in the folder.
    Unchanged,
    /// The folder's plugin does not check out; what is installed stays.
    Broken,
    /// It asks for more and that was not allowed; what is installed stays.
    Declined,
}

/// A plugin folder being worked in.
pub struct PluginDev {
    data_dir: PathBuf,
    folder: PathBuf,
    /// The plugin's name at the last sync.
    name: Option<String>,
}

impl PluginDev {
    pub fn new(data_dir: &Path, folder: &Path) -> DexResult<Self> {
        if !folder.is_dir() {
            return Err(DexError::plugin(format!(
                "'{}' is not a folder: `dexcli plugin new` makes one",
                folder.display()
            )));
        }
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            folder: std::path::absolute(folder)?,
            name: None,
        })
    }

    /// Check the folder and, if its plugin is fine, install it or bring the
    /// installed copy up to it. What is asked goes to `out` and its answers
    /// come from `answers`.
    pub async fn sync(
        &mut self,
        answers: &mut impl BufRead,
        out: &mut impl Write,
    ) -> DexResult<Synced> {
        let checked = check_plugin(&self.folder).await;
        if checked.problems > 0 {
            for line in &checked.lines {
                writeln!(out, "{line}")?;
            }
            writeln!(out, "Nothing changed: fix this and save again")?;
            return Ok(Synced::Broken);
        }
        // What the script logs as it starts is what an author wants to see.
        for line in checked
            .lines
            .iter()
            .filter(|line| line.starts_with("Log: "))
        {
            writeln!(out, "{line}")?;
        }
        let first = self.name.is_none();
        let name = read(&self.folder)?.name;
        if let Some(before) = self.name.replace(name.clone()) {
            if before != name {
                writeln!(
                    out,
                    "The name changed: '{before}' stays installed until \
                     `dexcli plugin uninstall {before}`"
                )?;
            }
        }
        // Said once, not at every save.
        if first {
            for line in (checked.lines.iter()).filter(|line| line.starts_with("Warning: ")) {
                writeln!(out, "{line}")?;
            }
        }
        if self.data_dir.join("plugins").join(&name).is_dir() {
            self.update(&name, answers, out)
        } else {
            self.install(answers, out)
        }
    }

    fn install(&self, answers: &mut impl BufRead, out: &mut impl Write) -> DexResult<Synced> {
        let manifest = install_plugin(&self.data_dir, &self.folder)?;
        writeln!(
            out,
            "Installed '{}' v{}",
            manifest.name,
            printable(&manifest.version)
        )?;
        let loader = open_plugin_loader(&self.data_dir)?;
        accept_plugin(&loader, &manifest, answers, out)?;
        Ok(Synced::Installed)
    }

    fn update(
        &self,
        name: &str,
        answers: &mut impl BufRead,
        out: &mut impl Write,
    ) -> DexResult<Synced> {
        let source = self.installed_source(name)?;
        let Some(update) = prepare_update_from(&self.data_dir, &self.folder, &source)? else {
            return Ok(Synced::Unchanged);
        };
        if update.may_be_another() {
            return Err(DexError::plugin(format!(
                "Nothing shows that this is the installed '{name}': \
                 `dexcli plugin uninstall {name}` first"
            )));
        }
        // Said, not asked: the folder is the author's own.
        for warning in update.warnings() {
            writeln!(out, "Note: {warning}")?;
        }
        let manifest = update.manifest().clone();
        let held = open_plugin_loader(&self.data_dir)?.granted(name);
        let Some(answer) = allowed_more(&manifest, held.as_ref(), answers, out)? else {
            writeln!(out, "Nothing changed: the installed version stays")?;
            return Ok(Synced::Declined);
        };
        update.apply(answer)?;
        writeln!(out, "Updated '{name}' v{}", printable(&manifest.version))?;
        if held.is_none() {
            writeln!(out, "It does not run until `dexcli plugin accept {name}`")?;
        }
        Ok(Synced::Updated)
    }

    /// Where the installed `name` is recorded to be from, which has to be the
    /// folder: a plugin from elsewhere is not to be written over.
    fn installed_source(&self, name: &str) -> DexResult<String> {
        let record = InstallRecords::new(&self.data_dir).load(name)?;
        let source = record.map(|record| record.source);
        let same = |source: &String| {
            let there = std::fs::canonicalize(source).ok();
            there.is_some() && there == std::fs::canonicalize(&self.folder).ok()
        };
        source.filter(same).ok_or_else(|| {
            DexError::plugin(format!(
                "'{name}' is installed from elsewhere: `dexcli plugin uninstall {name}` \
                 first, its settings stay"
            ))
        })
    }

    /// Sync now and then at every save, until the process ends. A save is taken
    /// once the files have stayed the same for one interval.
    pub async fn watch(
        mut self,
        answers: &mut impl BufRead,
        out: &mut impl Write,
    ) -> DexResult<()> {
        writeln!(
            out,
            "Watching {} (Ctrl+C stops; the plugin stays installed)",
            self.folder.display()
        )?;
        let mut taken = None;
        let mut last = folder_stamp(&self.folder);
        loop {
            if taken.as_ref() != Some(&last) {
                taken = Some(last.clone());
                if let Err(e) = self.sync(answers, out).await {
                    writeln!(out, "Not updated: {e}")?;
                }
                out.flush()?;
            }
            loop {
                tokio::time::sleep(INTERVAL).await;
                let now = folder_stamp(&self.folder);
                let settled = now == last;
                last = now;
                if settled {
                    break;
                }
            }
        }
    }
}

/// What to keep of the user's word on a version that asks for `manifest`'s
/// permissions: nothing new to ask is `Some(None)`, a no is `None`.
fn allowed_more(
    manifest: &PluginManifest,
    held: Option<&Grant>,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> DexResult<Option<Option<Grant>>> {
    match held.filter(|held| !held.refused && held.narrow(manifest).is_none()) {
        Some(held) => Ok(ask_consent(manifest, Some(held), answers, out)?
            .map(|refused| Some(Grant::of(manifest, &refused)))),
        None => Ok(Some(None)),
    }
}
