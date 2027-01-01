//! The certificates Windows trusts for the user's account.

use dexcore::{DexError, DexResult};
use std::ffi::c_void;
use windows::core::{w, HSTRING};
use windows::Win32::Security::Cryptography::{
    CertAddCertificateContextToStore, CertCloseStore, CertCreateCertificateContext,
    CertDeleteCertificateFromStore, CertDuplicateCertificateContext, CertFindCertificateInStore,
    CertFreeCertificateContext, CertOpenSystemStoreW, CERT_CONTEXT, CERT_FIND_EXISTING,
    CERT_FIND_FLAGS, CERT_FIND_SUBJECT_STR, CERT_STORE_ADD_REPLACE_EXISTING, HCERTSTORE,
    X509_ASN_ENCODING,
};

/// The name every certificate authority of Dexcord's is made with.
const AUTHORITY: &str = "Dexcord Proxy CA";

/// Where the certificates a user trusts are kept. Windows asks the user itself
/// before one is added or removed.
pub trait TrustStore {
    /// Whether the certificate `der` is trusted.
    fn trusts(&self, der: &[u8]) -> DexResult<bool>;
    /// Every trusted certificate authority that Dexcord made.
    fn ours(&self) -> DexResult<Vec<Vec<u8>>>;
    fn add(&self, der: &[u8]) -> DexResult<()>;
    fn remove(&self, der: &[u8]) -> DexResult<()>;
}

/// The "Trusted Root Certification Authorities" of the current user.
pub struct UserRootStore;

impl TrustStore for UserRootStore {
    fn trusts(&self, der: &[u8]) -> DexResult<bool> {
        let store = Store::open()?;
        let certificate = Certificate::new(der)?;
        Ok(store.same_as(&certificate).is_some())
    }

    fn ours(&self) -> DexResult<Vec<Vec<u8>>> {
        let store = Store::open()?;
        let name = HSTRING::from(AUTHORITY);
        let mut found = Vec::new();
        let mut previous: Option<*const CERT_CONTEXT> = None;
        loop {
            let next = store.find(
                CERT_FIND_SUBJECT_STR,
                name.as_ptr() as *const c_void,
                previous,
            );
            if next.is_null() {
                return Ok(found);
            }
            // SAFETY: `next` is a context the store just returned; its bytes
            // live as long as it does, and are copied at once. The next search
            // frees it.
            let der = unsafe {
                std::slice::from_raw_parts((*next).pbCertEncoded, (*next).cbCertEncoded as usize)
            };
            found.push(der.to_vec());
            previous = Some(next);
        }
    }

    fn add(&self, der: &[u8]) -> DexResult<()> {
        let store = Store::open()?;
        let certificate = Certificate::new(der)?;
        // SAFETY: the store and the context are open until dropped, after this.
        unsafe {
            CertAddCertificateContextToStore(
                store.0,
                certificate.0,
                CERT_STORE_ADD_REPLACE_EXISTING,
                None,
            )
        }
        .map_err(|e| DexError::config(format!("Windows did not add the certificate: {e}")))
    }

    fn remove(&self, der: &[u8]) -> DexResult<()> {
        let store = Store::open()?;
        let certificate = Certificate::new(der)?;
        let Some(found) = store.same_as(&certificate) else {
            return Ok(());
        };
        // SAFETY: deleting frees the context it is given, so it is given one of
        // its own and `found` still frees the other.
        unsafe { CertDeleteCertificateFromStore(CertDuplicateCertificateContext(Some(found.0))) }
            .map_err(|e| DexError::config(format!("Windows did not remove the certificate: {e}")))
    }
}

struct Store(HCERTSTORE);

impl Store {
    fn open() -> DexResult<Self> {
        // SAFETY: the name is a terminated string that outlives the call.
        unsafe { CertOpenSystemStoreW(None, w!("ROOT")) }
            .map(Self)
            .map_err(|e| DexError::config(format!("Cannot open the certificate store: {e}")))
    }

    /// The next certificate after `previous` that matches, or null.
    fn find(
        &self,
        kind: CERT_FIND_FLAGS,
        para: *const c_void,
        previous: Option<*const CERT_CONTEXT>,
    ) -> *mut CERT_CONTEXT {
        // SAFETY: the store is open, `para` is what `kind` asks for and lives
        // through the call, and `previous` came from this store.
        unsafe {
            CertFindCertificateInStore(self.0, X509_ASN_ENCODING, 0, kind, Some(para), previous)
        }
    }

    fn same_as(&self, certificate: &Certificate) -> Option<Certificate> {
        let found = self.find(CERT_FIND_EXISTING, certificate.0 as *const c_void, None);
        (!found.is_null()).then(|| Certificate(found))
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, closed once.
        if let Err(e) = unsafe { CertCloseStore(self.0, 0) } {
            tracing::warn!("Failed to close the certificate store: {e}");
        }
    }
}

/// A certificate as Windows holds it, never null.
struct Certificate(*mut CERT_CONTEXT);

impl Certificate {
    fn new(der: &[u8]) -> DexResult<Self> {
        // SAFETY: the bytes are copied by the call.
        let context = unsafe { CertCreateCertificateContext(X509_ASN_ENCODING, der) };
        if context.is_null() {
            return Err(DexError::config("Not a certificate"));
        }
        Ok(Self(context))
    }
}

impl Drop for Certificate {
    fn drop(&mut self) {
        // SAFETY: the context is this value's own, freed once.
        unsafe {
            let _ = CertFreeCertificateContext(Some(self.0));
        }
    }
}
