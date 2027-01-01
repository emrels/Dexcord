//! Restyling what Discord draws with the chosen theme, and bouncing from one
//! theme to the next.

use super::{request_frame, InsertFn, DETOURS, INSERT, SCALE};
use crate::ui::quad::{Hsla, Primitive};
use crate::ui::theme::{Theme, QUAD_SIZE};
use parking_lot::{Mutex, RwLock};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;

static THEME: RwLock<Option<Theme>> = RwLock::new(None);
/// The themes being changed from and to.
static CHANGE: Mutex<Option<(Theme, Theme)>> = Mutex::new(None);
/// Bits of the `f32` saying how far the menu is through that change.
static CHANGED: AtomicU32 = AtomicU32::new(0x3f80_0000);
/// Counts the changes, so that only the newest one's thread asks for frames.
static ROUND: AtomicU32 = AtomicU32::new(0);

/// Note how far the menu is through a change of theme.
pub(super) fn reached(done: f32) {
    CHANGED.store(done.to_bits(), Relaxed);
}

/// Restyle what Discord draws with `theme`. Once the menu is drawn, Discord
/// bounces over to it in step with the menu; a theme without any replacement
/// leaves Discord as it is.
pub fn set_theme(theme: Theme) {
    if DETOURS.get().is_none() {
        write_theme(theme);
        return;
    }
    let from = THEME.read().clone().unwrap_or_default();
    CHANGED.store(0.0f32.to_bits(), Relaxed);
    write_theme(from.toward(&theme, 0.0));
    *CHANGE.lock() = Some((from, theme));
    // Views GPUI has cached keep the colors they were given, so Discord is
    // asked to draw from scratch for as long as the colors are moving.
    let round = ROUND.fetch_add(1, Relaxed).wrapping_add(1);
    std::thread::spawn(move || {
        for _ in 0..300 {
            std::thread::sleep(Duration::from_millis(16));
            if ROUND.load(Relaxed) != round {
                break;
            }
            request_frame();
            if CHANGE.lock().is_none() {
                break;
            }
        }
    });
}

fn write_theme(theme: Theme) {
    let changes = theme.changes_anything();
    *THEME.write() = changes.then_some(theme);
}

/// Give the frame about to be drawn its step of a change of theme.
pub(super) fn turn_theme() {
    let Some(mut change) = CHANGE.try_lock() else {
        return;
    };
    let Some((from, to)) = change.as_ref() else {
        return;
    };
    let done = f32::from_bits(CHANGED.load(Relaxed));
    write_theme(from.toward(to, done));
    if done >= 1.0 {
        *change = None;
        // Whatever frame this is, one from scratch follows, so that no cached
        // view keeps a color from the way there.
        request_frame();
    }
}

/// What a solid color of Discord's is on screen under the theme in use.
pub(super) fn shown(color: Hsla) -> Hsla {
    let theme = THEME.try_read();
    let theme = theme.as_ref().and_then(|theme| theme.as_ref());
    theme.map_or(color, |theme| theme.recolor(color))
}

/// Hand a primitive of Discord's to GPUI, recolored if a theme says so.
pub(super) unsafe fn forward(scene: usize, primitive: *const u8) -> usize {
    // SAFETY: published by `install` before the detour was enabled.
    let original: InsertFn = unsafe { std::mem::transmute(INSERT.load(Relaxed)) };
    let theme = THEME.try_read();
    let Some(theme) = theme.as_ref().and_then(|theme| theme.as_ref()) else {
        // SAFETY: forwards GPUI's own arguments.
        return unsafe { original(scene, primitive) };
    };
    let mut copy = std::mem::MaybeUninit::<Primitive>::uninit();
    // SAFETY: GPUI passes a whole primitive, which the callee takes by moving
    // its bytes, so a recolored copy can stand in for it. Only the bytes a
    // quad defines are viewed, and `apply` ignores other primitives.
    unsafe {
        std::ptr::copy_nonoverlapping(primitive, copy.as_mut_ptr().cast(), size_of::<Primitive>());
        let scale = f32::from_bits(SCALE.load(Relaxed));
        theme.apply(&mut *copy.as_mut_ptr().cast::<[u8; QUAD_SIZE]>(), scale);
        original(scene, copy.as_ptr().cast())
    }
}
