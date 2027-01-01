//! `setup` and `uninstall --all`, against a certificate store of the test's
//! own. The user's store is only read.

use dexcli::{add_shortcut, remove_all, set_up, shortcut_in, Footprint, TrustStore, UserRootStore};
use dexcore::{DexError, DexResult, ProxyConfig};
use dexproxy::ca::{init_ca, is_limited};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn base64(text: &str) -> Vec<u8> {
    let digit = |byte: u8| match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let (mut held, mut bits, mut out) = (0_u32, 0, Vec::new());
    for value in text.bytes().filter_map(digit) {
        held = (held << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    out
}

/// A store in memory, which may refuse to remove, as a user who says no to
/// Windows does.
#[derive(Default)]
struct Store {
    trusted: RefCell<Vec<Vec<u8>>>,
    keeps: Cell<bool>,
}

impl TrustStore for Store {
    fn trusts(&self, der: &[u8]) -> DexResult<bool> {
        Ok(self.trusted.borrow().iter().any(|held| held == der))
    }

    fn ours(&self) -> DexResult<Vec<Vec<u8>>> {
        Ok(self.trusted.borrow().clone())
    }

    fn add(&self, der: &[u8]) -> DexResult<()> {
        self.trusted.borrow_mut().push(der.to_vec());
        Ok(())
    }

    fn remove(&self, der: &[u8]) -> DexResult<()> {
        if self.keeps.get() {
            return Err(DexError::config("refused"));
        }
        self.trusted.borrow_mut().retain(|held| held != der);
        Ok(())
    }
}

fn config(dir: &Path) -> ProxyConfig {
    ProxyConfig {
        ca_cert_path: Some(dir.join("ca-cert.der")),
        ca_key_path: Some(dir.join("ca-key.der")),
        ..ProxyConfig::default()
    }
}

fn certificate(dir: &Path) -> Vec<u8> {
    std::fs::read(dir.join("ca-cert.der")).unwrap()
}

/// What `setup` says when the user types `typed`.
async fn conversation(dir: &Path, store: &Store, typed: &str) -> DexResult<String> {
    let mut out = Vec::new();
    let program = dir.join("dexcli.exe");
    set_up(
        &config(dir),
        store,
        None,
        &program,
        &mut typed.as_bytes(),
        &mut out,
    )
    .await?;
    Ok(String::from_utf8(out).unwrap())
}

/// An authority as older versions made them, trusted in `store`.
fn older(dir: &Path, store: &Store) -> Vec<u8> {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut params = rcgen::CertificateParams::new(vec!["dexcord.local".to_string()]).unwrap();
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let der = params.self_signed(&key).unwrap().der().to_vec();
    std::fs::write(dir.join("ca-cert.der"), &der).unwrap();
    std::fs::write(dir.join("ca-key.der"), key.serialize_der()).unwrap();
    store.add(&der).unwrap();
    der
}

#[tokio::test]
async fn setup_trusts_the_certificate_only_if_told_to() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::default();
    for typed in ["", "n\n"] {
        let said = conversation(dir.path(), &store, typed).await.unwrap();
        assert!(said.contains("Not trusted"), "{said}");
        assert!(store.trusted.borrow().is_empty());
    }

    let said = conversation(dir.path(), &store, "y\n").await.unwrap();
    assert!(
        said.contains("Trusted.") && said.contains("dexcli launch"),
        "{said}"
    );
    assert_eq!(*store.trusted.borrow(), [certificate(dir.path())]);

    // Done once, it is not asked again.
    let said = conversation(dir.path(), &store, "").await.unwrap();
    assert!(said.contains("already trusts"), "{said}");
}

#[tokio::test]
async fn setup_replaces_an_unlimited_certificate_if_told_to() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::default();
    let old = older(dir.path(), &store);

    let said = conversation(dir.path(), &store, "n\n").await.unwrap();
    assert!(said.contains("any website"), "{said}");
    assert_eq!(certificate(dir.path()), old);

    // Windows keeps the old one: nothing changes.
    store.keeps.set(true);
    assert!(conversation(dir.path(), &store, "y\ny\n").await.is_err());
    assert_eq!(certificate(dir.path()), old);
    assert_eq!(*store.trusted.borrow(), [old.clone()]);

    store.keeps.set(false);
    conversation(dir.path(), &store, "y\ny\n").await.unwrap();
    let new = certificate(dir.path());
    assert!(is_limited(&new) && new != old);
    assert_eq!(*store.trusted.borrow(), [new.clone()]);
    // The key that goes with it is the one on disk.
    assert_eq!(init_ca(&config(dir.path())).await.unwrap().0.as_ref(), new);
}

/// Dexcord's folders, a shortcut and files beside a Discord.
struct Installed {
    root: TempDir,
    footprint: Footprint,
}

fn installed() -> Installed {
    let root = tempfile::tempdir().unwrap();
    let folder = |name: &str| {
        let path = root.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    };
    let footprint = Footprint {
        ca_files: vec![
            root.path().join("data").join("ca-key.der"),
            root.path().join("elsewhere-key.der"),
        ],
        data_dir: folder("data"),
        config_dir: folder("config"),
        start_menu: Some(folder("menu")),
        discord_dir: Some(folder("discord")),
    };
    std::fs::write(footprint.data_dir.join("kept.txt"), "stored").unwrap();
    std::fs::write(root.path().join("elsewhere-key.der"), "key").unwrap();
    for name in ["dexhost.dll", ".dexcord-native", "Discord.exe"] {
        std::fs::write(root.path().join("discord").join(name), "x").unwrap();
    }
    Installed { root, footprint }
}

fn removed(installed: &Installed, store: &Store, typed: &str) -> DexResult<bool> {
    let mut out = Vec::new();
    remove_all(&installed.footprint, store, &mut typed.as_bytes(), &mut out)
}

fn there(installed: &Installed) -> Vec<PathBuf> {
    [
        "data/kept.txt",
        "config",
        "discord/dexhost.dll",
        "discord/.dexcord-native",
        "menu/Dexcord.lnk",
        "elsewhere-key.der",
    ]
    .into_iter()
    .map(|path| installed.root.path().join(path))
    .filter(|path| path.exists())
    .collect()
}

#[test]
fn everything_is_removed_after_one_yes_and_nothing_before_it() {
    let installed = installed();
    let menu = installed.footprint.start_menu.clone().unwrap();
    add_shortcut(&menu, &installed.root.path().join("dexcli.exe")).unwrap();
    let store = Store::default();
    store.add(b"one").unwrap();
    store.add(b"two").unwrap();

    assert!(!removed(&installed, &store, "n\n").unwrap());
    assert_eq!(there(&installed).len(), 6);
    assert_eq!(store.trusted.borrow().len(), 2);

    // A certificate that stays keeps all else too.
    store.keeps.set(true);
    assert!(removed(&installed, &store, "y\n").is_err());
    assert_eq!(there(&installed).len(), 6);

    store.keeps.set(false);
    assert!(removed(&installed, &store, "y\n").unwrap());
    assert_eq!(there(&installed), Vec::<PathBuf>::new());
    assert!(store.trusted.borrow().is_empty());
    // Discord's own files are not Dexcord's.
    assert!(installed.root.path().join("discord/Discord.exe").exists());
}

#[test]
fn the_shortcut_starts_dexcord_with_errors_shown() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(shortcut_in(folder.path()), None);
    let link = add_shortcut(folder.path(), &folder.path().join("dexcli.exe")).unwrap();
    assert_eq!(shortcut_in(folder.path()), Some(link.clone()));
    let bytes = std::fs::read(link).unwrap();
    let arguments: Vec<u8> = "launch --show-errors"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert!(bytes.windows(arguments.len()).any(|w| w == arguments));
}

#[tokio::test]
async fn setup_offers_to_remove_what_it_does_not_use() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::default();
    store.add(b"forgotten").unwrap();

    let said = conversation(dir.path(), &store, "n\ny\n").await.unwrap();
    assert!(said.contains("1 Dexcord certificate(s)"), "{said}");
    assert_eq!(store.trusted.borrow().len(), 2);

    conversation(dir.path(), &store, "y\n").await.unwrap();
    assert_eq!(*store.trusted.borrow(), [certificate(dir.path())]);
}

#[tokio::test]
async fn setup_makes_the_shortcut_and_can_point_it_anew() {
    let dir = tempfile::tempdir().unwrap();
    let menu = tempfile::tempdir().unwrap();
    let store = Store::default();
    let mut questions = Vec::new();
    for typed in ["y\ny\n", "y\n"] {
        let mut out = Vec::new();
        set_up(
            &config(dir.path()),
            &store,
            Some(menu.path()),
            &dir.path().join("dexcli.exe"),
            &mut typed.as_bytes(),
            &mut out,
        )
        .await
        .unwrap();
        questions.push(String::from_utf8(out).unwrap());
        assert!(shortcut_in(menu.path()).is_some());
    }
    assert!(questions[0].contains("Add Dexcord to the Start menu?"));
    assert!(questions[1].contains("Point the Start menu's Dexcord"));
}

/// Reading only: adding or removing would ask the user.
#[tokio::test]
async fn the_users_store_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let (fresh, _) = init_ca(&config(dir.path())).await.unwrap();
    assert!(!UserRootStore.trusts(&fresh).unwrap());
    assert!(!UserRootStore
        .ours()
        .unwrap()
        .iter()
        .any(|der| *der == *fresh));
    assert!(UserRootStore.trusts(b"not a certificate").is_err());

    // One that Windows itself comes with is found.
    // Started from PowerShell 7, as CI does, it would look for its modules
    // where that one keeps them and find no `Cert:`.
    let exported = std::process::Command::new("powershell")
        .env_remove("PSModulePath")
        .args(["-NoProfile", "-Command"])
        .arg(
            "[Convert]::ToBase64String((Get-ChildItem Cert:\\LocalMachine\\Root | \
             Select-Object -First 1).RawData)",
        )
        .output()
        .unwrap();
    let text = String::from_utf8(exported.stdout).unwrap();
    let system = base64(text.trim());
    assert!(!system.is_empty());
    assert!(UserRootStore.trusts(&system).unwrap());
    // It is not Dexcord's to remove.
    assert!(!UserRootStore.ours().unwrap().contains(&system));
}
