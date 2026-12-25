//! Where the CLI keeps the proxy's certificate authority.

use dexcore::ProxyConfig;
use std::path::Path;

/// Keep the CA under `data_dir` unless the user configured another place.
/// Without fixed paths the proxy makes a new CA on every start, which no
/// client can have trusted.
pub fn persist_ca(proxy: &mut ProxyConfig, data_dir: &Path) {
    if proxy.ca_cert_path.is_none() && proxy.ca_key_path.is_none() {
        proxy.ca_cert_path = Some(data_dir.join("ca-cert.der"));
        proxy.ca_key_path = Some(data_dir.join("ca-key.der"));
    }
}
