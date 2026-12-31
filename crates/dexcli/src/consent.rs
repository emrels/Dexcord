//! Asking the user to accept what a plugin asks for.

use crate::plugins::permission_lines;
use dexcore::DexResult;
use dexplugin::capability::{Capability, Permission, RiskLevel};
use dexplugin::grant::Grant;
use dexplugin::loader::PluginLoader;
use dexplugin::manifest::PluginManifest;
use dexplugin::permission::PERMISSIONS;
use std::io::{self, BufRead, Write};

/// Ask on `out` about the installed plugin of `manifest`, and keep what is
/// answered: accepted, it is switched on.
pub fn accept_plugin(
    loader: &PluginLoader,
    manifest: &PluginManifest,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> DexResult<()> {
    let name = &manifest.name;
    let held = loader.granted(name);
    match ask_consent(manifest, held.as_ref(), answers, out)? {
        Some(refused) => {
            loader.accept(manifest, &refused)?;
            writeln!(out, "Accepted: plugin '{name}' is on")?;
        }
        None => writeln!(
            out,
            "Nothing changed. `dexcli plugin accept {name}` asks again"
        )?,
    }
    Ok(())
}

/// Show what `manifest` asks for on `out` and read the answers from `answers`;
/// `held` is what was accepted of the plugin before. Returns the optional
/// permissions the user refused, or `None` if the plugin was not accepted.
/// Anything but a yes is a no, the end of `answers` included.
pub fn ask_consent(
    manifest: &PluginManifest,
    held: Option<&Grant>,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> io::Result<Option<Vec<Permission>>> {
    let script = manifest.main.is_some();
    if script {
        for line in permission_lines(manifest) {
            writeln!(out, "{line}")?;
        }
        for entry in PERMISSIONS.iter().filter(|entry| {
            manifest.held().contains(&entry.permission)
                && held.is_some_and(|g| g.exceeded_by(manifest, entry.permission))
        }) {
            let name = entry.name;
            writeln!(
                out,
                "Needs more:  {name}, which you have not allowed before"
            )?;
        }
    } else {
        writeln!(out, "Compiled code: what it does cannot be read.")?;
        for capability in &manifest.capabilities {
            writeln!(out, "Capability:  {}", capability.description())?;
        }
    }

    let mut yes = |question: String| -> io::Result<bool> {
        write!(out, "{question} [y/N] ")?;
        out.flush()?;
        let mut answer = String::new();
        answers.read_line(&mut answer)?;
        let answer = answer.trim().to_ascii_lowercase();
        Ok(answer == "y" || answer == "yes")
    };
    // What can speak or act for the user is agreed to by itself.
    for entry in PERMISSIONS.iter().filter(|entry| {
        entry.risk == RiskLevel::Critical && manifest.permissions.contains(&entry.permission)
    }) {
        let question = format!(
            "\"{}\" is critical: it can {}. Allow that?",
            entry.name, entry.tells
        );
        if !yes(question)? {
            return Ok(None);
        }
    }
    let traffic = [Capability::Gateway, Capability::Rest, Capability::Native];
    for capability in (manifest.capabilities.iter()).filter(|c| !script && traffic.contains(c)) {
        let what = capability.description();
        if !yes(format!("Critical: \"{what}\". Allow that?"))? {
            return Ok(None);
        }
    }
    let mut refused = Vec::new();
    for entry in PERMISSIONS
        .iter()
        .filter(|entry| manifest.optional_permissions.contains(&entry.permission))
    {
        let question = format!(
            "It can do without \"{}\". Allow it to {}?",
            entry.name, entry.tells
        );
        if !yes(question)? {
            refused.push(entry.permission);
        }
    }
    let question = format!("Accept '{}' and switch it on?", manifest.name);
    Ok(yes(question)?.then_some(refused))
}
