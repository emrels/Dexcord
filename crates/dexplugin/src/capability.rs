//! Plugin capability system.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Plugin capabilities that gate access to different Dexcord features.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    /// Access to Gateway WebSocket events (read/modify/suppress)
    Gateway,
    /// Access to REST API requests/responses (read/modify)
    Rest,
    /// Access to UI injection (native GPUI elements)
    Ui,
    /// Access to native FFI (unsafe, requires explicit approval)
    Native,
    /// HTTP client for external requests
    Http,
    /// Persistent storage (key-value)
    Storage,
    /// Timers and intervals
    Timers,
    /// WebSocket client for external connections
    WebSocket,
}

impl Capability {
    /// All available capabilities.
    pub fn all() -> &'static [Capability] {
        &[
            Capability::Gateway,
            Capability::Rest,
            Capability::Ui,
            Capability::Native,
            Capability::Http,
            Capability::Storage,
            Capability::Timers,
            Capability::WebSocket,
        ]
    }

    /// Capabilities available in proxy-only mode (safe mode).
    pub fn proxy_mode() -> &'static [Capability] {
        &[
            Capability::Gateway,
            Capability::Rest,
            Capability::Ui,
            Capability::Http,
            Capability::Storage,
            Capability::Timers,
            Capability::WebSocket,
        ]
    }

    /// Capabilities requiring native injection layer.
    pub fn native_required() -> &'static [Capability] {
        &[Capability::Native]
    }

    /// Human-readable description.
    pub fn description(&self) -> &'static str {
        match self {
            Capability::Gateway => "Read, modify, or suppress Gateway WebSocket events",
            Capability::Rest => "Read or modify REST API requests and responses",
            Capability::Ui => "Draw its own panels and buttons over Discord",
            Capability::Native => "Direct unsafe FFI access to Discord internals",
            Capability::Http => "Make HTTP requests to external services",
            Capability::Storage => "Persistent key-value storage",
            Capability::Timers => "Set timeouts and intervals",
            Capability::WebSocket => "Open WebSocket connections to external services",
        }
    }

    /// Risk level for user consent.
    pub fn risk_level(&self) -> RiskLevel {
        match self {
            Capability::Gateway => RiskLevel::Low,
            Capability::Rest => RiskLevel::Low,
            Capability::Http => RiskLevel::Low,
            Capability::Storage => RiskLevel::Low,
            Capability::Timers => RiskLevel::Low,
            Capability::WebSocket => RiskLevel::Medium,
            Capability::Ui => RiskLevel::High,
            Capability::Native => RiskLevel::Critical,
        }
    }
}

/// What a script plugin asks for in its manifest, as `dexcord.d.ts` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Appearance,
    Interface,
    Messages,
    Outgoing,
    Storage,
    Network,
}

impl Permission {
    pub fn name(self) -> &'static str {
        match self {
            Permission::Appearance => "appearance",
            Permission::Interface => "interface",
            Permission::Messages => "messages",
            Permission::Outgoing => "outgoing",
            Permission::Storage => "storage",
            Permission::Network => "network",
        }
    }

    /// The part of the host it needs, or `None` while it is not available.
    pub fn capability(self) -> Option<Capability> {
        match self {
            Permission::Appearance | Permission::Interface => Some(Capability::Ui),
            Permission::Messages => Some(Capability::Gateway),
            Permission::Outgoing => Some(Capability::Rest),
            Permission::Storage => Some(Capability::Storage),
            _ => None,
        }
    }
}

/// Risk level for capability consent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiskLevel {
    Low,
    Medium,
    High,
    Critical,
}

/// Capability set for a plugin.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CapabilitySet {
    capabilities: HashSet<Capability>,
}

impl CapabilitySet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, cap: Capability) {
        self.capabilities.insert(cap);
    }

    pub fn remove(&mut self, cap: Capability) {
        self.capabilities.remove(&cap);
    }

    pub fn has(&self, cap: Capability) -> bool {
        self.capabilities.contains(&cap)
    }

    pub fn iter(&self) -> impl Iterator<Item = Capability> + '_ {
        self.capabilities.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.capabilities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.capabilities.is_empty()
    }

    /// Check if all required capabilities are available in the given mode.
    pub fn check_availability(&self, native_enabled: bool) -> Result<(), CapabilityError> {
        for cap in &self.capabilities {
            if *cap == Capability::Native && !native_enabled {
                return Err(CapabilityError::NativeRequired { capability: *cap });
            }
        }
        Ok(())
    }
}

impl FromIterator<Capability> for CapabilitySet {
    fn from_iter<T: IntoIterator<Item = Capability>>(iter: T) -> Self {
        Self {
            capabilities: iter.into_iter().collect(),
        }
    }
}

/// Capability-related errors.
#[derive(Debug, thiserror::Error)]
pub enum CapabilityError {
    #[error(
        "Capability {capability:?} requires native injection layer (not available in safe mode)"
    )]
    NativeRequired { capability: Capability },

    #[error("Capability {capability:?} denied by user")]
    Denied { capability: Capability },

    #[error("Unknown capability: {name}")]
    Unknown { name: String },
}

impl std::str::FromStr for Capability {
    type Err = CapabilityError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "gateway" => Ok(Capability::Gateway),
            "rest" => Ok(Capability::Rest),
            "ui" => Ok(Capability::Ui),
            "native" => Ok(Capability::Native),
            "http" => Ok(Capability::Http),
            "storage" => Ok(Capability::Storage),
            "timers" => Ok(Capability::Timers),
            "websocket" => Ok(Capability::WebSocket),
            _ => Err(CapabilityError::Unknown {
                name: s.to_string(),
            }),
        }
    }
}
