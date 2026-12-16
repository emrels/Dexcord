//! Logging initialization for Dexcord.

use crate::config::LoggingConfig;
use crate::error::{DexError, DexResult};
use std::fs::OpenOptions;
use std::sync::Arc;
use tracing_subscriber::{
    fmt::{self, format::FmtSpan},
    layer::SubscriberExt,
    util::SubscriberInitExt,
    EnvFilter, Layer,
};

/// Initialize global tracing subscriber based on config.
pub fn init() -> DexResult<()> {
    let config = LoggingConfig::default(); // Will be overridden by actual config later
    init_with_config(&config)
}

/// Initialize with specific config.
pub fn init_with_config(config: &LoggingConfig) -> DexResult<()> {
    let level = config
        .level
        .parse::<tracing::Level>()
        .unwrap_or(tracing::Level::INFO);

    let env_filter = EnvFilter::builder()
        .with_default_directive(level.into())
        .from_env_lossy();

    let registry = tracing_subscriber::registry().with(env_filter);

    // Console layer
    let console_layer = match config.format.as_str() {
        "json" => fmt::layer().json().with_span_events(FmtSpan::CLOSE).boxed(),
        "compact" => fmt::layer()
            .compact()
            .with_span_events(FmtSpan::CLOSE)
            .boxed(),
        _ => fmt::layer()
            .pretty()
            .with_span_events(FmtSpan::CLOSE)
            .boxed(),
    };

    let registry = registry.with(console_layer);

    // File layer if enabled
    if config.file_enabled {
        if let Some(data_dir) = directories::ProjectDirs::from("com", "dexcord", "Dexcord") {
            let log_dir = data_dir.data_dir().join("logs");
            std::fs::create_dir_all(&log_dir)?;

            let log_file = log_dir.join("dexcord.log");
            // Append so `dexcli launch` and its proxy child can share the log
            // file without truncating each other's entries.
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_file)?;

            let file_layer = fmt::layer()
                .json()
                .with_span_events(FmtSpan::CLOSE)
                .with_writer(Arc::new(file))
                .boxed();

            registry.with(file_layer).try_init()?;
        } else {
            registry.try_init()?;
        }
    } else {
        registry.try_init()?;
    }

    Ok(())
}

/// Initialize with a simple default for early startup (before config loads).
pub fn init_early() -> DexResult<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_span_events(FmtSpan::CLOSE)
        .try_init()
        .map_err(|e| DexError::internal(format!("Failed to init early logging: {e}")))
}
