//! Error types for Dexcord.

use thiserror::Error;

/// Top-level error type for all Dexcord crates.
#[derive(Error, Debug)]
pub enum DexError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("TOML parse error: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),

    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("TLS error: {0}")]
    Tls(#[from] rustls::Error),

    #[error("WebSocket error: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),

    #[error("Tracing init error: {0}")]
    TracingInit(#[from] tracing_subscriber::util::TryInitError),

    #[error("Proxy error: {message}")]
    Proxy { message: String },

    #[error("Plugin error: {message}")]
    Plugin { message: String },

    #[error("Plugin not found: {name}")]
    PluginNotFound { name: String },

    #[error("Plugin capability denied: {capability} for plugin {plugin}")]
    CapabilityDenied { capability: String, plugin: String },

    #[error("Signature scan failed: {reason}")]
    SignatureScan { reason: String },

    #[error("GPUI FFI error: {message}")]
    GpuiFfi { message: String },

    #[error("Injection error: {message}")]
    Injection { message: String },

    #[error("Configuration error: {message}")]
    Config { message: String },

    #[error("Version mismatch: expected {expected}, found {found}")]
    VersionMismatch { expected: String, found: String },

    #[error("Internal error: {message}")]
    Internal { message: String },
}

impl DexError {
    pub fn proxy(message: impl Into<String>) -> Self {
        Self::Proxy {
            message: message.into(),
        }
    }

    pub fn plugin(message: impl Into<String>) -> Self {
        Self::Plugin {
            message: message.into(),
        }
    }

    pub fn signature_scan(reason: impl Into<String>) -> Self {
        Self::SignatureScan {
            reason: reason.into(),
        }
    }

    pub fn gpui_ffi(message: impl Into<String>) -> Self {
        Self::GpuiFfi {
            message: message.into(),
        }
    }

    pub fn injection(message: impl Into<String>) -> Self {
        Self::Injection {
            message: message.into(),
        }
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::Config {
            message: message.into(),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal {
            message: message.into(),
        }
    }
}

/// Result type alias for Dexcord operations.
pub type DexResult<T> = Result<T, DexError>;
