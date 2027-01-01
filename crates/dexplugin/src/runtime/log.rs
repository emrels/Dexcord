//! What the host writes for a script: its log lines and the time.

use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{debug, error, info, trace, warn};

/// Maximum number of bytes forwarded from a plugin log call.
const MAX_LOG_MESSAGE_BYTES: usize = 8 * 1024;

pub(super) fn log_line(level: u32, message: &str) {
    let message = truncate_message(message);
    match level {
        0 => trace!(target: "dexplugin", "{}", message),
        1 => debug!(target: "dexplugin", "{}", message),
        2 => info!(target: "dexplugin", "{}", message),
        3 => warn!(target: "dexplugin", "{}", message),
        _ => error!(target: "dexplugin", "{}", message),
    }
}

pub(super) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

pub(super) fn truncate_message(message: &str) -> String {
    if message.len() <= MAX_LOG_MESSAGE_BYTES {
        return message.to_string();
    }

    let mut boundary = MAX_LOG_MESSAGE_BYTES;
    while boundary > 0 && !message.is_char_boundary(boundary) {
        boundary -= 1;
    }
    format!("{}… [truncated]", &message[..boundary])
}
