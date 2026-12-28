//! Applies plugins' style rules where GPUI computes an element's style, which
//! it does for layout, prepaint and paint alike.

use super::DrawFn;
use crate::ui::rules::{Rules, STYLE_SIZE};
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
/// Where Discord's executable lies; only names written there are read.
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
/// `element` is an `Interactivity` of the verified build.
unsafe fn own_id(element: usize) -> Option<(&'static str, Option<u64>)> {
    // SAFETY: its `Option<ElementId>`, which is at this offset.
    unsafe { name_of(element + ELEMENT_ID.load(Relaxed)) }
}

/// The name of an id, if it is one written in the executable, and its number.
///
/// # Safety
///
/// `id` points to an `ElementId` or `Option<ElementId>` of the verified build.
pub(super) unsafe fn name_of(id: usize) -> Option<(&'static str, Option<u64>)> {
    let word = |at: usize| {
        // SAFETY: every address read lies in the id.
        unsafe { ((id + at) as *const usize).read_unaligned() }
    };
    // `ElementId::Name` is 2, `ElementId::NamedInteger` 5; no id is neither.
    let tag = word(0) as u8;
    if tag != 2 && tag != 5 {
        return None;
    }
    let number = (tag == 5).then(|| word(8) as u64);
    let [start, end] = [IMAGE[0].load(Relaxed), IMAGE[1].load(Relaxed)];
    for at in [16, 24] {
        let (text, length) = (word(at), word(at + 8));
        if (start..end).contains(&text) && (1..=LONGEST_NAME).contains(&length) {
            // SAFETY: a name in the executable's own data, which stays loaded.
            let bytes = unsafe { std::slice::from_raw_parts(text as *const u8, length) };
            return std::str::from_utf8(bytes).ok().map(|name| (name, number));
        }
    }
    None
}
