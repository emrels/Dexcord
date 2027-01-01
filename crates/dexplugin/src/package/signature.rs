//! An author's signature on a plugin's files. It does not say who the author
//! is: it lets a later version be told from one somebody else made.

use dexcore::{DexError, DexResult};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The file of a package that holds its signature.
pub const SIGNATURE_FILE: &str = "dexcord-plugin.sig";
/// Put before what is signed, so that a signature of anything else is none of
/// a plugin.
const CONTEXT: &[u8] = b"dexcord plugin signature v1\n";
/// Largest key or signature file: both are far smaller.
const MOST_BYTES: u64 = 4096;

/// What [`SIGNATURE_FILE`] holds, both in hexadecimal.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signature {
    key: String,
    signature: String,
}

/// Write a new signing key to `path`, which must not exist. Returns the
/// [`fingerprint`] of its public half.
pub fn generate_key(path: &Path) -> DexResult<String> {
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| DexError::plugin("Cannot make a key"))?;
    let pair = read_pair(key.as_ref())?;
    let mut file = std::fs::File::create_new(path)
        .map_err(|e| DexError::plugin(format!("Cannot write {}: {e}", path.display())))?;
    file.write_all(key.as_ref())?;
    Ok(fingerprint(&hex(pair.public_key().as_ref())))
}

/// What [`SIGNATURE_FILE`] is to hold for `files`, each by its name in the
/// package, signed with the key at `key`.
pub fn sign(files: &[(String, PathBuf)], key: &Path) -> DexResult<Vec<u8>> {
    let pair = read_pair(&read_small(key)?)?;
    let signature = Signature {
        key: hex(pair.public_key().as_ref()),
        signature: hex(pair.sign(&digest(files)?).as_ref()),
    };
    toml::to_string(&signature)
        .map(String::into_bytes)
        .map_err(|e| DexError::plugin(format!("Cannot write the signature: {e}")))
}

/// The [`fingerprint`] of the public half of the signing key at `path`.
pub fn key_fingerprint(path: &Path) -> DexResult<String> {
    let pair = read_pair(&read_small(path)?)?;
    Ok(fingerprint(&hex(pair.public_key().as_ref())))
}

/// The public key `files` are signed with, in hexadecimal; `None` if none of
/// them is a signature. A signature that does not fit them is an error.
pub fn signer(files: &[(String, PathBuf)]) -> DexResult<Option<String>> {
    let Some((_, path)) = files.iter().find(|(name, _)| name == SIGNATURE_FILE) else {
        return Ok(None);
    };
    let unfit = || {
        DexError::plugin(format!(
            "{SIGNATURE_FILE} does not fit the plugin's files: they were changed after \
             signing, or it is not a signature"
        ))
    };
    let text = String::from_utf8(read_small(path)?).map_err(|_| unfit())?;
    let signature: Signature = toml::from_str(&text).map_err(|_| unfit())?;
    let key = unhex(&signature.key).ok_or_else(unfit)?;
    let signed = unhex(&signature.signature).ok_or_else(unfit)?;
    UnparsedPublicKey::new(&ED25519, &key)
        .verify(&digest(files)?, &signed)
        .map_err(|_| unfit())?;
    Ok(Some(hex(&key)))
}

/// The short form of a public key that people compare.
pub fn fingerprint(key: &str) -> String {
    let hash = hex(&Sha256::digest(key.as_bytes()));
    hash.chars().take(16).collect()
}

fn read_pair(pkcs8: &[u8]) -> DexResult<Ed25519KeyPair> {
    // Without saying anything of what the file holds: it may be a secret.
    Ed25519KeyPair::from_pkcs8(pkcs8)
        .map_err(|_| DexError::plugin("Not a signing key of `dexcli plugin keygen`"))
}

/// A hash over every file but the signature, by name, in one order. Lengths
/// come first, so that no two sets of files read alike.
fn digest(files: &[(String, PathBuf)]) -> DexResult<Vec<u8>> {
    let mut files: Vec<_> = (files.iter())
        .filter(|(name, _)| name != SIGNATURE_FILE)
        .collect();
    files.sort();
    let mut hash = Sha256::new();
    for (name, path) in files {
        for content in [name.as_bytes(), &std::fs::read(path)?] {
            hash.update((content.len() as u64).to_le_bytes());
            hash.update(content);
        }
    }
    Ok([CONTEXT, &hash.finalize()].concat())
}

fn read_small(path: &Path) -> DexResult<Vec<u8>> {
    let cannot = |e| DexError::plugin(format!("Cannot read {}: {e}", path.display()));
    let file = std::fs::File::open(path).map_err(cannot)?;
    let mut content = Vec::new();
    file.take(MOST_BYTES + 1).read_to_end(&mut content)?;
    if content.len() as u64 > MOST_BYTES {
        return Err(DexError::plugin(format!(
            "{} is over {} KiB, too large for a key or a signature",
            path.display(),
            MOST_BYTES >> 10
        )));
    }
    Ok(content)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    // Digits alone: `from_str_radix` would take a sign too.
    if text.len() % 2 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}
