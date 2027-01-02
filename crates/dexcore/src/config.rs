//! Configuration types for Dexcord.

use crate::error::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Root configuration for Dexcord.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DexConfig {
    /// Proxy server configuration
    pub proxy: ProxyConfig,

    /// Native injection configuration
    pub native: NativeConfig,

    /// Plugin configuration
    pub plugins: PluginsConfig,

    /// Logging configuration
    pub logging: LoggingConfig,

    /// What Discord itself is allowed to send
    pub privacy: PrivacyConfig,
}

/// Proxy server configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxyConfig {
    /// Enable the proxy server
    pub enabled: bool,

    /// Bind address for proxy server
    pub bind_addr: String,

    /// Port for proxy server
    pub port: u16,

    /// Path to CA certificate for MITM (generated if not exists)
    pub ca_cert_path: Option<PathBuf>,

    /// Path to CA private key (generated if not exists)
    pub ca_key_path: Option<PathBuf>,

    /// Discord install path (auto-detected if not set)
    pub discord_path: Option<PathBuf>,

    /// Launch Discord through proxy automatically
    pub auto_launch: bool,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bind_addr: "127.0.0.1".to_string(),
            port: 8080,
            ca_cert_path: None,
            ca_key_path: None,
            discord_path: None,
            auto_launch: false,
        }
    }
}

/// Native injection configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NativeConfig {
    /// Enable native injection layer
    pub enabled: bool,

    /// Injection method: "side-load" or "standard"
    pub method: String,

    /// Path to injected DLL (dexhost.dll)
    pub dll_path: Option<PathBuf>,

    /// Auto-disable on signature mismatch
    pub auto_disable_on_mismatch: bool,

    /// Signature database path
    pub signatures_path: Option<PathBuf>,
}

impl Default for NativeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            method: "side-load".to_string(),
            dll_path: None,
            auto_disable_on_mismatch: true,
            signatures_path: None,
        }
    }
}

/// Plugin system configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginsConfig {
    /// Enable plugin system
    pub enabled: bool,

    /// Directory for installed plugins
    pub plugins_dir: Option<PathBuf>,

    /// Directory for built-in plugins
    pub builtin_plugins_dir: Option<PathBuf>,

    /// Allow unsigned plugins (dev mode)
    pub allow_unsigned: bool,

    /// Ask GitHub for newer plugin releases when the proxy starts. Off by
    /// default: nothing contacts anyone unless the user asks.
    pub check_updates: bool,
}

impl Default for PluginsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            plugins_dir: None,
            builtin_plugins_dir: None,
            allow_unsigned: false,
            check_updates: false,
        }
    }
}

/// What Discord itself is allowed to send.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PrivacyConfig {
    /// Turn off Discord's own crash and error reports, which say that the
    /// client was modified. Uses Discord's switch for it, when Dexcord starts
    /// Discord.
    pub block_crash_reports: bool,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            block_crash_reports: true,
        }
    }
}

/// Logging configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    /// Log level: error, warn, info, debug, trace
    pub level: String,

    /// Log format: json, pretty, compact
    pub format: String,

    /// Log to file (in data dir)
    pub file_enabled: bool,

    /// Max log file size (MB)
    pub max_file_size_mb: u64,

    /// Max log files to keep
    pub max_files: u32,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: "info".to_string(),
            format: "pretty".to_string(),
            file_enabled: true,
            max_file_size_mb: 10,
            max_files: 5,
        }
    }
}

impl DexConfig {
    /// Load configuration from file, or create default.
    pub fn load_or_default(path: &std::path::Path) -> DexResult<Self> {
        if path.exists() {
            let content = std::fs::read_to_string(path)?;
            let config: DexConfig = toml::from_str(&content)?;
            Ok(config)
        } else {
            Ok(Self::default())
        }
    }

    /// Switch one setting of the file at `path`, making it if need be, and
    /// leave its other settings as they are; comments are not kept.
    pub fn set_flag(path: &std::path::Path, section: &str, key: &str, on: bool) -> DexResult<()> {
        let mut file: toml::Table = match std::fs::read_to_string(path) {
            Ok(content) => toml::from_str(&content)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
            Err(e) => return Err(e.into()),
        };
        let table = file
            .entry(section)
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let table = table
            .as_table_mut()
            .ok_or_else(|| DexError::config(format!("[{section}] is not a table")))?;
        table.insert(key.to_string(), toml::Value::Boolean(on));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Beside it first, so that it is never there half written.
        let beside = path.with_extension("toml.new");
        std::fs::write(&beside, toml::to_string_pretty(&file)?)?;
        std::fs::rename(&beside, path)?;
        Ok(())
    }

    /// Save configuration to file.
    pub fn save(&self, path: &std::path::Path) -> DexResult<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }
}
