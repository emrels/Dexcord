//! Applies plugins' style rules where GPUI computes an element's style, which
//! it does for layout, prepaint and paint alike.

use super::DrawFn;
use crate::ui::rules::{name_in_id, Name, Rules, ID_SIZE, STYLE_SIZE};
use dexcore::scene::PluginScene;
use parking_lot::Mutex;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

/// The newest rules, until the thread that draws takes them.
static LATEST: Mutex<Option<Rules>> = Mutex::new(None);
/// Set by the user to have no rule applied: a rule may hide the very button
/// that leads to the plugin's switch.
static SUSPENDED: AtomicBool = AtomicBool::new(false);
/// Trampoline to the original function.
pub(super) static COMPUTE_STYLE: AtomicUsize = AtomicUsize::new(0);
/// Offset in `Interactivity` of the element's own id.
pub(super) static ELEMENT_ID: AtomicUsize = AtomicUsize::new(0);
/// Where Discord's executable lies; names outside an id are read only there.
pub(super) static IMAGE: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

thread_local! {
    /// The rules of the frame being made: they may only change between frames,
    /// or layout and painting would disagree.
    static ACTIVE: RefCell<Rules> = RefCell::default();
}

const LONGEST_NAME: usize = 80;

/// Take the rules of `scenes` into use from the next frame on.
pub(super) fn set(scenes: &[PluginScene]) {
    *LATEST.lock() = Some(Rules::new(scenes));
}

/// Stop applying every rule, or apply them again; returns whether they are
/// now off. Call on the thread that draws, between frames.
pub(super) fn toggle_suspended() -> bool {
    !SUSPENDED.fetch_xor(true, Relaxed)
}

/// Call before GPUI makes a frame. Skips new rules rather than wait.
pub(super) fn begin_frame() {
    if let Some(rules) = LATEST.try_lock().and_then(|mut latest| latest.take()) {
        ACTIVE.with(|active| {
            if let Ok(mut active) = active.try_borrow_mut() {
                *active = rules;
            }
        });
    }
}

/// `Interactivity::compute_style_internal`, which returns the style through its
/// first argument and takes the element as its second.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe extern "system-unwind" fn on_compute_style(
    style: usize,
    element: usize,
    c: usize,
    d: usize,
    e: usize,
    f: usize,
    g: usize,
    h: usize,
) -> usize {
    // SAFETY: published by `install` before the detour was enabled.
    let original: DrawFn = unsafe { std::mem::transmute(COMPUTE_STYLE.load(Relaxed)) };
    // SAFETY: forwards GPUI's own register and stack arguments.
    let result = unsafe { original(style, element, c, d, e, f, g, h) };
    // A panic of ours must not unwind into Discord.
    let _ = std::panic::catch_unwind(|| restyle(element, style));
    result
}

fn restyle(element: usize, style: usize) {
    if SUSPENDED.load(Relaxed) {
        return;
    }
    ACTIVE.with(|rules| {
        let Ok(rules) = rules.try_borrow() else {
            return;
        };
        if rules.is_empty() {
            return;
        }
        // SAFETY: `element` is the `Interactivity` GPUI passed.
        let Some((name, number)) = (unsafe { own_id(element) }) else {
            return;
        };
        if let Some(look) = rules.look(name, number) {
            // SAFETY: the function just wrote a whole `Style` there.
            look.apply(unsafe { &mut *(style as *mut [u8; STYLE_SIZE]) });
        }
    });
}

/// The element's own name, and the number its id carries if any. Elements
/// without an id of their own have none, whatever surrounds them.
///
/// # Safety
///
/// `element` is an `Interactivity` of the verified build, and the name is not
/// used once it is gone.
unsafe fn own_id<'a>(element: usize) -> Option<(&'a str, Option<u64>)> {
    // SAFETY: its `Option<ElementId>`, which is at this offset.
    unsafe { name_of(element + ELEMENT_ID.load(Relaxed)) }
}

/// The name of an id and its number. A name outside the id is read only if it
/// is written in the executable.
///
/// # Safety
///
/// `id` points to an `ElementId` or `Option<ElementId>` of the verified build,
/// and the name is not used once that id is gone.
pub(super) unsafe fn name_of<'a>(id: usize) -> Option<(&'a str, Option<u64>)> {
    // SAFETY: the caller's id.
    let id = unsafe { &*(id as *const [u8; ID_SIZE]) };
    let (name, number) = name_in_id(id)?;
    let text = match name {
        Name::Inline(text) => text,
        Name::Static { address, length } => {
            let image = IMAGE[0].load(Relaxed)..IMAGE[1].load(Relaxed);
            if !image.contains(&address) || !(1..=LONGEST_NAME).contains(&length) {
                return None;
            }
            // SAFETY: a name in the executable's own data, which stays loaded.
            let bytes = unsafe { std::slice::from_raw_parts(address as *const u8, length) };
            std::str::from_utf8(bytes).ok()?
        }
    };
    Some((text, number))
}
