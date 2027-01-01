//! Putting a waiting version in place, with the user asked what needs asking.

use super::PendingUpdate;
use crate::consent::{accept_plugin, ask_consent};
use crate::plugin_identity::set_aside_root;
use dexcore::DexResult;
use dexplugin::grant::Grant;
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::printable;
use dexplugin::permission;
use std::io::{BufRead, Write};

/// Put the version that waits in place of the installed one, after asking what
/// needs asking on `out`: first about anything that is warned of. A no leaves
/// the installed version.
pub fn replace_plugin(
    loader: &PluginLoader,
    mut update: PendingUpdate,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> DexResult<()> {
    let manifest = update.manifest().clone();
    let name = &manifest.name;
    let version = printable(&manifest.version);
    writeln!(out, "'{name}' {} -> {version}", update.replaced_version())?;
    for warning in update.warnings() {
        writeln!(out, "  {warning}")?;
    }
    if !update.warnings().is_empty() && !agreed("Replace it?", answers, out)? {
        writeln!(out, "Nothing changed")?;
        return Ok(());
    }
    if update.may_be_another() {
        let question = "It may be another plugin. Hand it the settings, stored data and \
                        permissions of the installed one? Only if you know it is the same one";
        if agreed(question, answers, out)? {
            update.is_the_same();
        }
    }
    let keeps = update.keeps_holdings();
    let aside = set_aside_root(&update.data_dir, name);
    let held = loader.granted(name).filter(|_| keeps);
    let needs_more = |held: &&Grant| held.narrow(&manifest).is_none();
    let answer = match held.as_ref().filter(needs_more) {
        // Asked before anything changes.
        Some(held) => match ask_consent(&manifest, Some(held), answers, out)? {
            Some(refused) => Some(Grant::of(&manifest, &refused)),
            None => {
                writeln!(out, "Nothing changed: the installed version stays")?;
                return Ok(());
            }
        },
        None => None,
    };
    let asked = answer.is_some();
    update.apply(answer)?;
    writeln!(out, "Plugin '{name}' is now v{version}")?;
    if !keeps {
        writeln!(
            out,
            "It has none of the settings, stored data and permissions of the one it replaced"
        )?;
        if aside.is_dir() {
            writeln!(out, "What was set aside is in {}", aside.display())?;
        }
    }
    match held {
        None => accept_plugin(loader, &manifest, answers, out)?,
        Some(held) if !asked => {
            let off: Vec<&str> = (manifest.optional_permissions.iter())
                .filter(|optional| !permission::allows(&held.permissions, **optional))
                .map(|optional| optional.name())
                .collect();
            if !off.is_empty() {
                writeln!(
                    out,
                    "Off until you allow them: {} (dexcli plugin accept {name})",
                    off.join(", ")
                )?;
            }
        }
        Some(_) => {}
    }
    Ok(())
}

fn agreed(question: &str, answers: &mut impl BufRead, out: &mut impl Write) -> DexResult<bool> {
    write!(out, "{question} [y/N] ")?;
    out.flush()?;
    let mut answer = String::new();
    answers.read_line(&mut answer)?;
    let answer = answer.trim().to_ascii_lowercase();
    Ok(answer == "y" || answer == "yes")
}
