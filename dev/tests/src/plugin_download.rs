//! Fetching a plugin from a local stand-in for where its author publishes it.

use dexcli::{download_client, file_hash, open_plugin_loader, pack_plugin, same_place, Source};
use dexplugin::record::InstallRecords;
use rcgen::{CertificateParams, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::ServerConfig;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

/// An HTTPS server on this computer that answers each path with its bytes, and
/// a client that trusts it. `/moved` sends on to `/fresh.zip`, `/plain` to an
/// address without TLS, and `/endless` sends more than an archive may hold
/// without saying how much.
async fn server(files: HashMap<&'static str, Vec<u8>>) -> (String, reqwest::Client) {
    let key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let certificate = CertificateParams::new(vec!["localhost".to_string()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let der = certificate.der().to_vec();
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(der.clone())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
        )
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!(
        "https://localhost:{}",
        listener.local_addr().unwrap().port()
    );
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let Ok(mut stream) = acceptor.accept(stream).await else {
                continue;
            };
            let mut buffer = [0u8; 2048];
            let read = stream.read(&mut buffer).await.unwrap_or_default();
            let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let path = request.split(' ').nth(1).unwrap_or_default();
            let path = path.split('?').next().unwrap_or_default();
            let head = |status: &str, extra: &str| {
                format!("HTTP/1.1 {status}\r\n{extra}connection: close\r\n\r\n")
            };
            let (head, body) = match (path, files.get(path)) {
                ("/moved", _) => (
                    head("302 Found", "location: /fresh.zip\r\ncontent-length: 0\r\n"),
                    Vec::new(),
                ),
                ("/plain", _) => (
                    head(
                        "302 Found",
                        "location: http://localhost:9/fresh.zip\r\ncontent-length: 0\r\n",
                    ),
                    Vec::new(),
                ),
                ("/endless", _) => (head("200 OK", ""), vec![0; 33 * 1024 * 1024]),
                (_, Some(body)) => (
                    head("200 OK", &format!("content-length: {}\r\n", body.len())),
                    body.clone(),
                ),
                (_, None) => (head("404 Not Found", "content-length: 0\r\n"), Vec::new()),
            };
            // The client may hang up as soon as it has seen enough.
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(&body).await;
            let _ = stream.shutdown().await;
        }
    });
    let client = download_client()
        .add_root_certificate(reqwest::Certificate::from_der(&der).unwrap())
        .no_proxy()
        .build()
        .unwrap();
    (base, client)
}

/// The `.zip` of the script plugin `fresh` at `version`, and its hash.
fn archive(version: &str) -> (Vec<u8>, String) {
    let folder = tempfile::tempdir().unwrap();
    let manifest = format!(
        "name = \"fresh\"\nversion = \"{version}\"\ndescription = \"Test\"\nmain = \"main.js\"\n"
    );
    std::fs::write(folder.path().join("dexcord-plugin.toml"), manifest).unwrap();
    std::fs::write(folder.path().join("main.js"), "export default () => {};").unwrap();
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("fresh.zip");
    pack_plugin(folder.path(), Some(&file), None).unwrap();
    (std::fs::read(&file).unwrap(), file_hash(&file).unwrap())
}

fn left_in_staging(data: &Path) -> usize {
    std::fs::read_dir(data.join("plugin-staging")).map_or(0, |found| found.count())
}

#[tokio::test]
async fn a_plugin_is_installed_and_updated_from_an_address() {
    let (first, first_hash) = archive("1.0.0");
    let (second, second_hash) = archive("1.1.0");
    let files = HashMap::from([("/fresh.zip", first), ("/next.zip", second)]);
    let (base, client) = server(files).await;
    let data = tempfile::tempdir().unwrap();
    let records = InstallRecords::new(data.path());

    // Through a redirect, and recorded as the address that was given.
    let address = format!("{base}/moved");
    // As a release page may print it.
    let shouted = first_hash.to_uppercase();
    let source = Source::locate(data.path(), &client, &address, Some(&shouted))
        .await
        .unwrap();
    assert_eq!(source.install(data.path()).unwrap().version, "1.0.0");
    drop(source);
    assert_eq!(records.load("fresh").unwrap().unwrap().source, address);
    assert_eq!(left_in_staging(data.path()), 0);

    let address = format!("{base}/next.zip");
    let source = Source::locate(data.path(), &client, &address, Some(&second_hash))
        .await
        .unwrap();
    let update = source.prepare_update(data.path()).unwrap().unwrap();
    // Another address is told of.
    let said = update.warnings().join("\n");
    assert!(said.contains("installed from"), "{said}");
    update.apply(None).unwrap();
    drop(source);
    let record = records.load("fresh").unwrap().unwrap();
    assert_eq!((record.version.as_str(), record.source), ("1.1.0", address));
    assert_eq!(left_in_staging(data.path()), 0);
    let loader = open_plugin_loader(data.path()).unwrap();
    assert_eq!(loader.get("fresh").unwrap().version, "1.1.0");
}

#[tokio::test]
async fn only_the_expected_file_is_taken() {
    let (content, hash) = archive("1.0.0");
    let (_, other) = archive("9.0.0");
    let (base, client) = server(HashMap::from([("/fresh.zip", content)])).await;
    let data = tempfile::tempdir().unwrap();

    let plain = base.replace("https://", "http://");
    let with_password = base.replace("https://", "https://me:secret@");
    for (address, sha256, says) in [
        (format!("{base}/fresh.zip"), None, "--sha256"),
        (format!("{base}/fresh.zip"), Some("abc"), "64 hexadecimal"),
        (
            format!("{base}/fresh.zip"),
            Some(other.as_str()),
            "not the file",
        ),
        (format!("{base}/gone.zip"), Some(hash.as_str()), "404"),
        (
            format!("{base}/endless"),
            Some(hash.as_str()),
            "at most 32 MiB",
        ),
        (format!("{base}/plain"), Some(hash.as_str()), "Cannot fetch"),
        (
            format!("{plain}/fresh.zip"),
            Some(hash.as_str()),
            "https only",
        ),
        (
            format!("{with_password}/fresh.zip"),
            Some(hash.as_str()),
            "password",
        ),
    ] {
        let refused = Source::locate(data.path(), &client, &address, sha256)
            .await
            .err()
            .unwrap_or_else(|| panic!("{address} was taken"))
            .to_string();
        assert!(refused.contains(says), "{address}: {refused}");
        assert!(!refused.contains("secret"), "{refused}");
        assert_eq!(left_in_staging(data.path()), 0, "{address}");
    }
    assert!(!data.path().join("plugins").join("fresh").exists());
}

#[tokio::test]
async fn a_hash_holds_a_file_here_too() {
    let (content, hash) = archive("1.0.0");
    let (_, other) = archive("9.0.0");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("fresh.zip");
    std::fs::write(&file, content).unwrap();
    let data = tempfile::tempdir().unwrap();
    let client = download_client().build().unwrap();
    let file = file.display().to_string();
    let folder = dir.path().display().to_string();
    let locate = |given: String, sha256: String| {
        let (data, client) = (data.path().to_path_buf(), client.clone());
        async move {
            let found = Source::locate(&data, &client, &given, Some(&sha256)).await;
            found.map(|source| source.install(&data).map(|plugin| plugin.version))
        }
    };
    assert!(locate(file.clone(), other).await.is_err());
    assert!(locate(folder, hash.clone()).await.is_err());
    assert_eq!(locate(file, hash).await.unwrap().unwrap(), "1.0.0");
}

#[test]
fn a_release_of_the_same_repository_is_the_same_place() {
    let release = |owner: &str, tag: &str| {
        format!("https://github.com/{owner}/fresh/releases/download/{tag}/fresh.zip")
    };
    assert!(same_place(&release("ayla", "v1"), &release("ayla", "v2")));
    assert!(!same_place(
        &release("ayla", "v1"),
        &release("mallory", "v2")
    ));
    assert!(same_place("C:\\fresh", "C:\\fresh"));
    assert!(!same_place(
        "https://a.test/1/fresh.zip",
        "https://a.test/2/fresh.zip"
    ));
}
