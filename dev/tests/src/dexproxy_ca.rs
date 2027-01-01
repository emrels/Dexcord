//! What the proxy's certificate authority can vouch for.

use dexcore::ProxyConfig;
use dexproxy::ca::{init_ca, is_limited, HostCertResolver};
use rustls::client::danger::ServerCertVerifier;
use rustls::client::WebPkiServerVerifier;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::RootCertStore;
use std::path::Path;
use std::sync::Arc;

fn config(dir: &Path) -> ProxyConfig {
    ProxyConfig {
        ca_cert_path: Some(dir.join("ca-cert.der")),
        ca_key_path: Some(dir.join("ca-key.der")),
        ..ProxyConfig::default()
    }
}

/// Whether a client that trusts the resolver's authority takes the certificate
/// it makes for `host`.
fn is_taken(resolver: &HostCertResolver, host: &str) -> bool {
    let certified = resolver.resolve_for_host(host).unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(resolver.ca_cert().clone()).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
        .build()
        .unwrap();
    let name = ServerName::try_from(host.to_string()).unwrap();
    verifier
        .verify_server_cert(
            &certified.cert[0],
            &certified.cert[1..],
            &name,
            &[],
            UnixTime::now(),
        )
        .is_ok()
}

#[tokio::test]
async fn a_new_authority_vouches_for_discord_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let (cert, key) = init_ca(&config(dir.path())).await.unwrap();
    assert!(is_limited(&cert));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let resolver = HostCertResolver::new(cert, key, provider);

    for host in [
        "discord.com",
        "ptb.discord.com",
        "gateway.discord.gg",
        "cdn.discordapp.com",
        "eu.discord.media",
    ] {
        assert!(is_taken(&resolver, host), "{host}");
    }
    for host in [
        "example.com",
        "discord.com.example.com",
        "notdiscord.com",
        "discordapp.net",
        "127.0.0.1",
        "::1",
    ] {
        assert!(!is_taken(&resolver, host), "{host}");
    }
}

/// Names alone would leave a copied key able to sign programs that Windows
/// trusts.
#[tokio::test]
async fn an_authority_limited_in_names_alone_is_not_enough() {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut params = rcgen::CertificateParams::new(vec!["dexcord.local".to_string()]).unwrap();
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    params.name_constraints = Some(rcgen::NameConstraints {
        permitted_subtrees: vec![rcgen::GeneralSubtree::DnsName("discord.com".to_string())],
        excluded_subtrees: Vec::new(),
    });
    assert!(!is_limited(params.self_signed(&key).unwrap().der()));
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    assert!(is_limited(params.self_signed(&key).unwrap().der()));
}

/// One made before authorities were limited goes on being used as it is.
#[tokio::test]
async fn an_unlimited_authority_is_told_apart_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut params = rcgen::CertificateParams::new(vec!["dexcord.local".to_string()]).unwrap();
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let old: CertificateDer<'static> = params.self_signed(&key).unwrap().der().clone();
    let config = config(dir.path());
    std::fs::write(config.ca_cert_path.as_ref().unwrap(), &old).unwrap();
    std::fs::write(config.ca_key_path.as_ref().unwrap(), key.serialize_der()).unwrap();

    let (cert, _) = init_ca(&config).await.unwrap();
    assert_eq!(cert, old);
    assert!(!is_limited(&cert));
}
