//! Preparing this computer for Dexcord, and taking everything of it away again.

use crate::shortcut::{add_shortcut, shortcut_in};
use crate::trust::TrustStore;
use dexcore::{DexError, DexResult, ProxyConfig};
use dexproxy::ca::{init_ca, is_limited};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Files Dexcord puts beside Discord.
const NATIVE: [&str; 2] = ["dexhost.dll", ".dexcord-native"];

/// What of Dexcord is on this computer, beside the certificate.
pub struct Footprint {
    /// The certificate authority and its key, which the configuration may keep
    /// outside the folders.
    pub ca_files: Vec<PathBuf>,
    /// Plugins, what they stored, themes, the certificate and logs.
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub start_menu: Option<PathBuf>,
    /// The folder of the Discord Dexcord was installed into, if known.
    pub discord_dir: Option<PathBuf>,
}

/// Make the proxy's certificate authority if there is none, have the user
/// decide whether Windows trusts it, and offer a shortcut in `start_menu` to
/// `program`. `proxy` names where the authority is kept.
pub async fn set_up(
    proxy: &ProxyConfig,
    store: &dyn TrustStore,
    start_menu: Option<&Path>,
    program: &Path,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> DexResult<()> {
    let (Some(cert_path), Some(key_path)) = (&proxy.ca_cert_path, &proxy.ca_key_path) else {
        return Err(DexError::config(
            "Set both proxy.ca_cert_path and proxy.ca_key_path, or neither",
        ));
    };
    let mut certificate = init_ca(proxy).await?.0;

    if !is_limited(&certificate) {
        writeln!(
            out,
            "Your certificate was made by an older Dexcord: it can vouch for any website."
        )?;
        if agreed(
            "Replace it with one for Discord's domains only? Quit Discord first.",
            answers,
            out,
        )? {
            // Trust goes first: if Windows keeps it, nothing has changed.
            store.remove(&certificate)?;
            for file in [cert_path, key_path, &cert_path.with_extension("pem")] {
                remove_file(file)?;
            }
            certificate = init_ca(proxy).await?.0;
        }
    }

    // Whatever is decided below: an old one is a risk by itself.
    remove_others(&certificate, store, answers, out)?;

    if store.trusts(&certificate)? {
        writeln!(out, "Windows already trusts your Dexcord certificate.")?;
    } else {
        writeln!(
            out,
            "To run plugins, Dexcord reads Discord's traffic on this computer."
        )?;
        writeln!(
            out,
            "For that Windows has to trust a certificate made for you alone."
        )?;
        writeln!(
            out,
            "Its key is a file in {}: do not share it.",
            folder_of(key_path)
        )?;
        if !agreed("Trust it? Windows will ask you too.", answers, out)? {
            writeln!(out, "Not trusted: plugins will not run. `dexcli launch --no-proxy` starts the menu and themes alone.")?;
            return Ok(());
        }
        store.add(&certificate)?;
        if !store.trusts(&certificate)? {
            return Err(DexError::config("Windows did not add the certificate"));
        }
        writeln!(out, "Trusted.")?;
    }

    if let Some(folder) = start_menu {
        // One that is there may start a program that has since moved.
        let question = match shortcut_in(folder) {
            Some(_) => "Point the Start menu's Dexcord at this program?",
            None => "Add Dexcord to the Start menu?",
        };
        if agreed(question, answers, out)? {
            let link = add_shortcut(folder, program)?;
            writeln!(out, "Added {}", link.display())?;
        }
    }
    writeln!(
        out,
        "Quit Discord completely, then start Dexcord from the Start menu or with `dexcli launch`."
    )?;
    Ok(())
}

/// Offer to stop trusting authorities of Dexcord's that are no longer used:
/// their keys may be anywhere.
fn remove_others(
    current: &[u8],
    store: &dyn TrustStore,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> DexResult<()> {
    let others: Vec<Vec<u8>> = (store.ours()?.into_iter())
        .filter(|certificate| certificate != current)
        .collect();
    if others.is_empty() {
        return Ok(());
    }
    writeln!(
        out,
        "Windows also trusts {} Dexcord certificate(s) that this setup does not use.",
        others.len()
    )?;
    if agreed("Remove them? Windows will ask you too.", answers, out)? {
        for certificate in &others {
            store.remove(certificate)?;
        }
        writeln!(out, "Removed.")?;
    }
    Ok(())
}

/// Take away everything Dexcord put on this computer but its own program,
/// after one question. Returns whether it was done.
pub fn remove_all(
    footprint: &Footprint,
    store: &dyn TrustStore,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> DexResult<bool> {
    let certificates = store.ours()?;
    let shortcut = footprint.start_menu.as_deref().and_then(shortcut_in);
    let folders: Vec<&PathBuf> = [&footprint.data_dir, &footprint.config_dir]
        .into_iter()
        .filter(|folder| folder.is_dir())
        .collect();
    let beside_discord =
        (footprint.discord_dir.iter()).flat_map(|dir| NATIVE.iter().map(|name| dir.join(name)));
    // Those in the folders go with them.
    let elsewhere = (footprint.ca_files.iter())
        .filter(|file| !folders.iter().any(|folder| file.starts_with(folder)))
        .cloned();
    let files: Vec<PathBuf> = (beside_discord.chain(elsewhere))
        .filter(|file| file.is_file())
        .collect();

    writeln!(out, "Quit Discord and Dexcord first. This removes:")?;
    if !certificates.is_empty() {
        writeln!(
            out,
            "  {} Dexcord certificate(s) Windows trusts",
            certificates.len()
        )?;
    }
    for file in shortcut.iter().chain(&files) {
        writeln!(out, "  {}", file.display())?;
    }
    for folder in &folders {
        writeln!(out, "  {}", folder.display())?;
    }
    writeln!(
        out,
        "Your plugins, what they stored, your themes and settings are in those folders."
    )?;
    if !agreed("Remove all of it? It cannot be undone.", answers, out)? {
        writeln!(out, "Nothing removed")?;
        return Ok(false);
    }

    // First, and all or nothing: a certificate that stays trusted is not to be
    // forgotten about.
    for certificate in &certificates {
        store.remove(certificate)?;
    }
    for file in shortcut.iter().chain(&files) {
        remove_file(file)?;
    }
    for folder in folders {
        // Of a link only the link goes: say where the rest still is.
        let target = std::fs::read_link(folder).ok();
        std::fs::remove_dir_all(folder)
            .map_err(|e| DexError::config(format!("Cannot remove {}: {e}", folder.display())))?;
        if let Some(target) = target {
            writeln!(
                out,
                "{} was a link: what is in {} is still there.",
                folder.display(),
                target.display()
            )?;
        }
    }
    writeln!(
        out,
        "Removed. What is left is the folder of Dexcord's own program: delete it yourself."
    )?;
    Ok(true)
}

fn remove_file(file: &Path) -> DexResult<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(DexError::config(format!(
            "Cannot remove {}: {e}",
            file.display()
        ))),
        _ => Ok(()),
    }
}

fn folder_of(file: &Path) -> String {
    file.parent().unwrap_or(file).display().to_string()
}

fn agreed(question: &str, answers: &mut impl BufRead, out: &mut impl Write) -> DexResult<bool> {
    write!(out, "{question} [y/N] ")?;
    out.flush()?;
    let mut answer = String::new();
    answers.read_line(&mut answer)?;
    let answer = answer.trim().to_ascii_lowercase();
    Ok(answer == "y" || answer == "yes")
}
