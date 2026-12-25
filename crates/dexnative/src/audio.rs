//! Plays the menu's sounds through Windows, mixed into Discord's own volume.

use crate::ui::sound::{wav, Cue};
use once_cell::sync::Lazy;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

// Playback is asynchronous, so the buffers have to live as long as the process.
static OPEN: Lazy<Vec<u8>> = Lazy::new(|| wav(Cue::Open));
static CLOSE: Lazy<Vec<u8>> = Lazy::new(|| wav(Cue::Close));

/// Synthesize the sounds ahead of the first click.
pub fn prepare() {
    Lazy::force(&OPEN);
    Lazy::force(&CLOSE);
}

/// Start playing `cue`, cutting off the one still sounding.
pub fn play(cue: Cue) {
    let sound: &'static [u8] = match cue {
        Cue::Open => &OPEN,
        Cue::Close => &CLOSE,
    };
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
