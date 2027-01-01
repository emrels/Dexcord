//! Certificate Authority and SNI leaf certificate resolver for MITM proxy.

use crate::proxy::DEFAULT_INTERCEPT_SUFFIXES;
use dexcore::{DexError, DexResult, ProxyConfig};
use parking_lot::RwLock;
use rcgen::{
    date_time_ymd, CertificateParams, CidrSubnet, DistinguishedName, DnType, GeneralSubtree,
    Issuer, KeyPair, NameConstraints, SanType, PKCS_ECDSA_P256_SHA256,
};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tracing::warn;

/// How a certificate says which names it may vouch for (OID 2.5.29.30).
const NAME_CONSTRAINTS_OID: &[u8] = &[0x06, 0x03, 0x55, 0x1d, 0x1e];
/// And for what purposes (OID 2.5.29.37).
const EXTENDED_KEY_USAGE_OID: &[u8] = &[0x06, 0x03, 0x55, 0x1d, 0x25];

/// Whether the authority of `der` is limited to some names and purposes. Those
/// made before they were are not, and stay in use until replaced.
pub fn is_limited(der: &[u8]) -> bool {
    [NAME_CONSTRAINTS_OID, EXTENDED_KEY_USAGE_OID]
        .iter()
        .all(|oid| der.windows(oid.len()).any(|window| window == *oid))
}

/// Initialize or load the CA certificate and key.
pub async fn init_ca(
    config: &ProxyConfig,
) -> DexResult<(CertificateDer<'static>, PrivateKeyDer<'static>)> {
    if let (Some(cert_path), Some(key_path)) = (&config.ca_cert_path, &config.ca_key_path) {
        if cert_path.exists() && key_path.exists() {
            return load_ca(cert_path, key_path).await;
        }
    }

    generate_ca(config).await
}

/// Load existing CA from disk.
async fn load_ca(
    cert_path: &Path,
    key_path: &Path,
) -> DexResult<(CertificateDer<'static>, PrivateKeyDer<'static>)> {
    let cert_der = fs::read(cert_path)?;
    let key_der = fs::read(key_path)?;

    ensure_ca_pem(cert_path, &cert_der)?;
    if !is_limited(&cert_der) {
        warn!(
            "The certificate authority in {} can vouch for any website: `dexcli setup` replaces it",
            cert_path.display()
        );
    }

    let cert = CertificateDer::from(cert_der);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));

    Ok((cert, key))
}

fn ca_certificate_params() -> DexResult<CertificateParams> {
    let mut params = CertificateParams::new(vec!["dexcord.local".to_string()])
        .map_err(|e| DexError::proxy(format!("CA params error: {e}")))?;
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, "Dexcord Proxy CA");
    params
        .distinguished_name
        .push(DnType::OrganizationName, "Dexcord");
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Constrained(0));
    // Whoever copies the key can stand in for Discord, and for nothing else:
    // not for another website, and without the purpose below Windows would take
    // programs and mail signed with it. No address is excepted: none is read.
    let every_address = [
        CidrSubnet::V4([0; 4], [0; 4]),
        CidrSubnet::V6([0; 16], [0; 16]),
    ];
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    params.name_constraints = Some(NameConstraints {
        permitted_subtrees: (DEFAULT_INTERCEPT_SUFFIXES.iter())
            .map(|domain| GeneralSubtree::DnsName(domain.to_string()))
            .collect(),
        excluded_subtrees: every_address
            .into_iter()
            .map(GeneralSubtree::IpAddress)
            .collect(),
    });
    params.key_usages = vec![
        rcgen::KeyUsagePurpose::KeyCertSign,
        rcgen::KeyUsagePurpose::CrlSign,
    ];
    params.not_before = date_time_ymd(2025, 1, 1);
    params.not_after = date_time_ymd(2035, 1, 1);
    Ok(params)
}

/// Generate a new CA certificate and key.
async fn generate_ca(
    config: &ProxyConfig,
) -> DexResult<(CertificateDer<'static>, PrivateKeyDer<'static>)> {
    let key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
        .map_err(|e| DexError::proxy(format!("Key generation error: {e}")))?;
    let params = ca_certificate_params()?;

    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| DexError::proxy(format!("Create cert error: {e}")))?;

    let cert_der = cert.der().to_vec();
    let key_der = key_pair.serialize_der();

    if let (Some(cert_path), Some(key_path)) = (&config.ca_cert_path, &config.ca_key_path) {
        if let Some(parent) = cert_path.parent() {
            fs::create_dir_all(parent)?;
        }
        if let Some(parent) = key_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(cert_path, &cert_der)?;
        fs::write(key_path, &key_der)?;
        ensure_ca_pem(cert_path, &cert_der)?;
    }

    let cert = CertificateDer::from(cert_der);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));

    Ok((cert, key))
}

/// Convert DER-encoded X.509 certificate bytes into PEM format.
pub fn cert_der_to_pem(der: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::with_capacity(der.len().div_ceil(3) * 4);
    for chunk in der.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let n = (b0 << 16) | (b1 << 8) | b2;
        b64.push(TABLE[(n >> 18) & 0x3f] as char);
        b64.push(TABLE[(n >> 12) & 0x3f] as char);
        if chunk.len() > 1 {
            b64.push(TABLE[(n >> 6) & 0x3f] as char);
        } else {
            b64.push('=');
        }
        if chunk.len() > 2 {
            b64.push(TABLE[n & 0x3f] as char);
        } else {
            b64.push('=');
        }
    }

    let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
    for line in b64.as_bytes().chunks(64) {
        if let Ok(s) = std::str::from_utf8(line) {
            pem.push_str(s);
            pem.push('\n');
        }
    }
    pem.push_str("-----END CERTIFICATE-----\n");
    pem
}

fn ensure_ca_pem(cert_path: &Path, cert_der: &[u8]) -> DexResult<()> {
    let pem_path = cert_path.with_extension("pem");
    // Always rewritten: a regenerated CA must not leave the old one here.
    fs::write(pem_path, cert_der_to_pem(cert_der))?;
    Ok(())
}

/// Generate a leaf certificate and private key for the given hostname signed by the CA.
pub fn get_cert_for_host(
    host: &str,
    _ca_cert: &CertificateDer<'static>,
    ca_key: &PrivateKeyDer<'static>,
) -> DexResult<(CertificateDer<'static>, PrivateKeyDer<'static>)> {
    let normalized = host.trim().to_ascii_lowercase();
    let mut params = if let Ok(ip) = normalized.parse::<std::net::IpAddr>() {
        let mut p = CertificateParams::new(Vec::new())
            .map_err(|e| DexError::proxy(format!("Leaf params error: {e}")))?;
        p.subject_alt_names.push(SanType::IpAddress(ip));
        p
    } else {
        CertificateParams::new(vec![normalized.clone()])
            .map_err(|e| DexError::proxy(format!("Leaf params error: {e}")))?
    };

    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, &normalized);
    params.is_ca = rcgen::IsCa::NoCa;
    params.key_usages = vec![
        rcgen::KeyUsagePurpose::DigitalSignature,
        rcgen::KeyUsagePurpose::KeyEncipherment,
    ];
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    params.not_before = date_time_ymd(2025, 1, 1);
    params.not_after = date_time_ymd(2028, 1, 1);

    let leaf_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
        .map_err(|e| DexError::proxy(format!("Leaf key generation error: {e}")))?;
    let leaf_key_der = leaf_key.serialize_der();

    let ca_key_pkcs8 = PrivatePkcs8KeyDer::from(ca_key.secret_der().to_vec());
    let ca_key_pair = KeyPair::from_pkcs8_der_and_sign_algo(&ca_key_pkcs8, &PKCS_ECDSA_P256_SHA256)
        .map_err(|e| DexError::proxy(format!("CA key parse error: {e}")))?;
    let ca_params = ca_certificate_params()?;
    let ca_issuer = Issuer::from_params(&ca_params, &ca_key_pair);

    let leaf_cert = params
        .signed_by(&leaf_key, &ca_issuer)
        .map_err(|e| DexError::proxy(format!("Create leaf cert error: {e}")))?;

    let cert_der = leaf_cert.der().to_vec();

    Ok((
        CertificateDer::from(cert_der),
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key_der)),
    ))
}

/// SNI-based leaf certificate cache and TLS resolver.
#[derive(Debug)]
pub struct HostCertResolver {
    ca_cert: CertificateDer<'static>,
    ca_key: PrivateKeyDer<'static>,
    provider: Arc<CryptoProvider>,
    cache: RwLock<HashMap<String, Arc<CertifiedKey>>>,
}

impl HostCertResolver {
    /// Create a new host certificate resolver backed by the given CA and crypto provider.
    pub fn new(
        ca_cert: CertificateDer<'static>,
        ca_key: PrivateKeyDer<'static>,
        provider: Arc<CryptoProvider>,
    ) -> Self {
        Self {
            ca_cert,
            ca_key,
            provider,
            cache: RwLock::new(HashMap::new()),
        }
    }

    /// Get or generate a signed `CertifiedKey` for `host`.
    pub fn resolve_for_host(&self, host: &str) -> DexResult<Arc<CertifiedKey>> {
        let key_name = host.trim().to_ascii_lowercase();
        if let Some(existing) = self.cache.read().get(&key_name) {
            return Ok(Arc::clone(existing));
        }

        let (leaf_cert, leaf_key) = get_cert_for_host(&key_name, &self.ca_cert, &self.ca_key)?;
        let signing_key = self
            .provider
            .key_provider
            .load_private_key(leaf_key)
            .map_err(DexError::Tls)?;
        let certified = Arc::new(CertifiedKey::new(
            vec![leaf_cert, self.ca_cert.clone()],
            signing_key,
        ));

        let mut cache = self.cache.write();
        let entry = cache
            .entry(key_name)
            .or_insert_with(|| Arc::clone(&certified));
        Ok(Arc::clone(entry))
    }

    /// Return the CA certificate DER bytes.
    pub fn ca_cert(&self) -> &CertificateDer<'static> {
        &self.ca_cert
    }
}

impl ResolvesServerCert for HostCertResolver {
    fn resolve(&self, client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let sni = client_hello.server_name().unwrap_or("discord.com");
        self.resolve_for_host(sni).ok()
    }
}

/// Per-connection certificate resolver that falls back to the CONNECT target host when SNI is absent.
#[derive(Debug)]
pub struct ConnectionCertResolver {
    inner: Arc<HostCertResolver>,
    fallback_host: String,
}

impl ConnectionCertResolver {
    /// Wrap a shared `HostCertResolver` with a fallback hostname for connections without SNI.
    pub fn new(inner: Arc<HostCertResolver>, fallback_host: String) -> Self {
        Self {
            inner,
            fallback_host,
        }
    }
}

impl ResolvesServerCert for ConnectionCertResolver {
    fn resolve(&self, client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let host = client_hello
            .server_name()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.fallback_host);
        self.inner.resolve_for_host(host).ok()
    }
}
