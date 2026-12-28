//! Hands the plugins' panels from the thread that fetches them to the thread
//! that draws, which never waits for it.

use crate::ui::panels::Panels;
use crate::ui::slots::Slots;
use crate::ui::text::TextPainter;
use dexcore::scene::{PluginScene, UiEvent};
use parking_lot::Mutex;

/// The latest scenes, and whether the drawing side has yet to take them.
static LATEST: Mutex<(Vec<PluginScene>, bool)> = Mutex::new((Vec::new(), false));
/// Buttons of plugin panels pressed since they were last taken.
pub(super) static PRESSES: Mutex<Vec<UiEvent>> = Mutex::new(Vec::new());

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
pub(super) fn refresh(panels: &mut Panels, slots: &mut Slots, text: &TextPainter) {
    if let Some(mut latest) = LATEST.try_lock() {
        if std::mem::take(&mut latest.1) {
            slots.set_scenes(&latest.0, text);
            panels.set_scenes(latest.0.clone());
        }
    }
}

/// Take the presses on plugin buttons since the last call.
pub fn take_presses() -> Vec<UiEvent> {
    std::mem::take(&mut *PRESSES.lock())
}
