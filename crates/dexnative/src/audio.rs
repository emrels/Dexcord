//! Plays the menu's chime through Windows, mixed into Discord's own volume.

use crate::ui::sound::wav;
use once_cell::sync::Lazy;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

// Playback is asynchronous, so the buffer has to live as long as the process.
static CHIME: Lazy<Vec<u8>> = Lazy::new(wav);

/// Synthesize the chime ahead of the first click.
pub fn prepare() {
    Lazy::force(&CHIME);
}

/// Start the chime, from the beginning if it is still sounding.
pub fn play() {
    let sound: &'static [u8] = &CHIME;
    // SAFETY: with `SND_MEMORY` the pointer is a WAV image, not a string, and
    // it stays valid while the sound plays. A missing audio device only fails
    // the call.
    let _ = unsafe {
        PlaySoundW(
            PCWSTR(sound.as_ptr().cast()),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
}
