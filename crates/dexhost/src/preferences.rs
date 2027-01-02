//! Dexcord's own settings as the menu shows them, and its changes written to
//! the configuration file.

use dexcore::{DexConfig, DexResult};
use dexnative::ui::preferences_page::Preference;
use std::path::PathBuf;

const CRASH_REPORTS: &str = "block_crash_reports";
const UPDATES: &str = "check_updates";

/// The file `dexcli launch` read, which it names for this process.
fn config_path() -> PathBuf {
    std::env::var_os(dexcore::CONFIG_PATH_VAR)
        .map(PathBuf::from)
        .unwrap_or_else(|| dexcore::config_dir().join("config.toml"))
}

/// The settings the menu offers, as the file has them now. None if the file
/// cannot be read: a switch must not show what is not so.
pub fn read() -> Vec<Preference> {
    let config = match DexConfig::load_or_default(&config_path()) {
        Ok(config) => config,
        Err(e) => {
            tracing::warn!("Dexcord's settings are not offered: {e}");
            return Vec::new();
        }
    };
    let preference = |key: &str, label: &str, note: &str, on| Preference {
        key: key.to_string(),
        label: label.to_string(),
        note: note.to_string(),
        on,
    };
    vec![
        preference(
            CRASH_REPORTS,
            "Block crash reports",
            "They tell Discord it was modified",
            config.privacy.block_crash_reports,
        ),
        preference(
            UPDATES,
            "Check plugin updates",
            "Asks GitHub; the log names newer ones",
            config.plugins.check_updates,
        ),
    ]
}

/// Persist what the menu switched.
pub fn save(key: &str, on: bool) -> DexResult<()> {
    let section = match key {
        CRASH_REPORTS => "privacy",
        UPDATES => "plugins",
        _ => return Ok(()),
    };
    DexConfig::set_flag(&config_path(), section, key, on)
}
