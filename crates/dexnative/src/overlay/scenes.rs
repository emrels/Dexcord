//! Hands the plugins' panels from the thread that fetches them to the thread
//! that draws, which never waits for it.

use super::State;
use dexcore::scene::{PluginScene, UiEvent};
use parking_lot::{Condvar, Mutex};
use std::time::Duration;

/// The latest scenes, and whether the drawing side has yet to take them.
static LATEST: Mutex<(Vec<PluginScene>, bool)> = Mutex::new((Vec::new(), false));
/// What the user did to the plugins' items since it was last taken.
static PRESSES: Mutex<Vec<UiEvent>> = Mutex::new(Vec::new());
static PRESSED: Condvar = Condvar::new();

/// Show the plugins' panels from the next frame on.
pub fn set_scenes(scenes: Vec<PluginScene>) {
    {
        let mut latest = LATEST.lock();
        if latest.0 == scenes {
            return;
        }
        super::styles::set(&scenes);
        *latest = (scenes, true);
    }
    super::request_frame();
}

/// Bring what is drawn up to date. Skips a round rather than wait.
pub(super) fn refresh(state: &mut State) {
    if let Some(mut latest) = LATEST.try_lock() {
        if std::mem::take(&mut latest.1) {
            state.slots.set_scenes(&latest.0, &state.text);
            state.composer.set_scenes(&latest.0, &state.text);
            for closed in state.popups.set_scenes(&latest.0) {
                press(closed);
            }
            state.panels.set_scenes(latest.0.clone());
        }
    }
}

/// Queue something to tell a plugin.
pub(super) fn press(event: UiEvent) {
    PRESSES.lock().push(event);
    PRESSED.notify_one();
}

/// Take the presses on plugin buttons since the last call.
pub fn take_presses() -> Vec<UiEvent> {
    std::mem::take(&mut *PRESSES.lock())
}

/// Wait until there is a press to take, but no longer than `longest`.
pub fn wait_for_press(longest: Duration) {
    let mut presses = PRESSES.lock();
    if presses.is_empty() {
        PRESSED.wait_for(&mut presses, longest);
    }
}
