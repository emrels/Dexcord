//! Makes room for plugins' items in Discord's title bar: a layout node of our
//! own, added to the row holding the back and forward arrows, which GPUI then
//! lays out with them. Discord gets no new element, only space taken. That end
//! of the bar is free; the other holds Dexcord's button and Discord's own.

use super::styles::name_of;
use crate::builds::Build;
use crate::ui::quad::Rect;
use crate::ui::rules::{DISPLAY, ID_SIZE, STYLE_SIZE};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// `TaffyLayoutEngine::request_layout`: the engine, a key to keep the node
/// under, the style, the rem size, the scale and the children.
pub(super) type RequestFn =
    unsafe extern "system-unwind" fn(usize, u64, *const u8, f32, f32, *const u64, usize) -> u64;
/// `TaffyLayoutEngine::layout_bounds`: where the result goes, the engine, the
/// node and the scale.
type BoundsFn = unsafe extern "system-unwind" fn(*mut [f32; 4], usize, u64, f32);

/// Trampoline to the original `request_layout`.
pub(super) static REQUEST_LAYOUT: AtomicUsize = AtomicUsize::new(0);
static LAYOUT_BOUNDS: AtomicUsize = AtomicUsize::new(0);
/// Offsets in `Window` of its layout engine and of the ids around what is
/// being laid out.
static ENGINE: AtomicUsize = AtomicUsize::new(0);
static ID_STACK: AtomicUsize = AtomicUsize::new(0);

/// Sizes in the style: `Length`s of a tag (0 is pixels, above 2 automatic) and
/// a value.
const WIDTH: usize = 0x1d8;
const HEIGHT: usize = 0x1e0;
const MIN_WIDTH: usize = 0x1e8;
const PIXELS: u32 = 0;
const FRACTION: u32 = 2;
const FLEX: u8 = 1;
/// The row's own height.
const ROW_HEIGHT: f32 = 32.0;
const BAR: &str = "title-bar";
/// The ids of the arrows' buttons start like this. Another row of the bar has
/// the same size and style; only an arrow's icon tells them apart.
const ARROW: &str = "nav-";
/// Tells our node from all of GPUI's.
const KEY: u64 = 0xd3c0_0000_0000_0001;
const MOST_CHILDREN: usize = 16;
/// Entries of the id stack kept inline, and the size of each.
const INLINE: usize = 32;
const ENTRY: usize = ID_SIZE;
const LONGEST_STACK: usize = 200;

#[derive(Clone, Copy)]
struct Node {
    engine: usize,
    id: u64,
    scale: f32,
}

thread_local! {
    /// The window whose frame is being drawn, and the room to ask for.
    static WINDOW: Cell<usize> = const { Cell::new(0) };
    static ROOM: Cell<f32> = const { Cell::new(0.0) };
    /// Our node of this frame, and whether the whole bar was laid out in it.
    static NODE: Cell<Option<Node>> = const { Cell::new(None) };
    static BAR_LAID: Cell<bool> = const { Cell::new(false) };
    /// The style of an arrow's icon seen in this frame: a plain leaf whose size
    /// is all that has to change. The arrows' row is the next one laid out.
    static LEAF: RefCell<Option<[u8; STYLE_SIZE]>> = const { RefCell::new(None) };
}

pub(super) fn install(build: &Build, base: usize, trampoline: usize) {
    REQUEST_LAYOUT.store(trampoline, Relaxed);
    LAYOUT_BOUNDS.store(base + build.layout_bounds, Relaxed);
    ENGINE.store(build.layout_engine, Relaxed);
    ID_STACK.store(build.id_stack, Relaxed);
}

/// Call before GPUI makes a frame of `window`, asking for `room` logical
/// pixels in its title bar.
pub(super) fn begin_frame(window: usize, room: f32) {
    WINDOW.set(window);
    ROOM.set(room);
    NODE.set(None);
    BAR_LAID.set(false);
    LEAF.with(|leaf| *leaf.borrow_mut() = None);
}

/// Where the room ended up, or `None` when this frame did not lay the bar
/// out, so what was there before still stands. Call once every element is laid
/// out and before GPUI drops the layout, that is, as `draw_roots` returns.
pub(super) fn take_room() -> Option<Option<Rect>> {
    let Some(node) = NODE.take() else {
        return BAR_LAID.get().then_some(None);
    };
    let mut bounds = [0.0; 4];
    // SAFETY: published by `install`; the node was made in this frame by the
    // same engine.
    unsafe {
        let layout_bounds: BoundsFn = std::mem::transmute(LAYOUT_BOUNDS.load(Relaxed));
        layout_bounds(&mut bounds, node.engine, node.id, node.scale);
    }
    let [x, y, w, h] = bounds;
    let sane = bounds
        .iter()
        .all(|v| v.is_finite() && (0.0..1e5).contains(v));
    Some((sane && w > 0.0 && h > 0.0).then(|| Rect::new(x, y, w, h)))
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe extern "system-unwind" fn on_request_layout(
    engine: usize,
    key: u64,
    style: *const u8,
    rem: f32,
    scale: f32,
    children: *const u64,
    count: usize,
) -> u64 {
    // SAFETY: published by `install` before the detour was enabled.
    let original: RequestFn = unsafe { std::mem::transmute(REQUEST_LAYOUT.load(Relaxed)) };
    // Ours is filled in place so that a panic leaves GPUI's call as it was.
    let mut with_ours = [0u64; MOST_CHILDREN + 1];
    let room = ROOM.get();
    let window = WINDOW.get();
    let wanted = room > 0.0
        && window != 0
        && engine == window + ENGINE.load(Relaxed)
        && NODE.get().is_none();
    if wanted {
        // A panic of ours must not unwind into Discord.
        let row = std::panic::catch_unwind(|| {
            // SAFETY: `style` is a whole `Style`, and `window` the window
            // whose engine this is.
            unsafe { look_at(window, style, count) }
        });
        if let Ok(Some(mut leaf)) = row {
            for at in [WIDTH, MIN_WIDTH] {
                leaf[at..at + 4].copy_from_slice(&PIXELS.to_le_bytes());
                leaf[at + 4..at + 8].copy_from_slice(&room.to_le_bytes());
            }
            // SAFETY: a childless node with a style GPUI made, in the frame
            // that made it.
            let id = unsafe {
                original(
                    engine,
                    KEY,
                    leaf.as_ptr(),
                    rem,
                    scale,
                    with_ours.as_ptr(),
                    0,
                )
            };
            // SAFETY: GPUI passes `count` children, at most `MOST_CHILDREN`.
            unsafe { std::ptr::copy_nonoverlapping(children, with_ours.as_mut_ptr(), count) };
            with_ours[count] = id;
            NODE.set(Some(Node { engine, id, scale }));
            // SAFETY: GPUI's arguments with one more child.
            return unsafe {
                original(
                    engine,
                    key,
                    style,
                    rem,
                    scale,
                    with_ours.as_ptr(),
                    count + 1,
                )
            };
        }
    }
    // SAFETY: forwards GPUI's own arguments.
    unsafe { original(engine, key, style, rem, scale, children, count) }
}

/// Look at one layout request. For the arrows' row, returns the style to make
/// our node from.
///
/// # Safety
///
/// `style` is a `Style` and `window` a `Window` of the verified build.
unsafe fn look_at(window: usize, style: *const u8, count: usize) -> Option<[u8; STYLE_SIZE]> {
    // SAFETY: a whole `Style`.
    let style = unsafe { &*style.cast::<[u8; STYLE_SIZE]>() };
    let length = |at: usize| {
        let word = |at: usize| [style[at], style[at + 1], style[at + 2], style[at + 3]];
        (
            u32::from_le_bytes(word(at)),
            f32::from_le_bytes(word(at + 4)),
        )
    };
    let (width, height) = (length(WIDTH), length(HEIGHT));
    // An icon: a square leaf of a few pixels.
    if count == 0 {
        let small = width.0 == PIXELS && height == width && (12.0..=24.0).contains(&width.1);
        // SAFETY: the window's id stack.
        if small && unsafe { is_arrow(window) } {
            LEAF.with(|leaf| *leaf.borrow_mut() = Some(*style));
        }
        return None;
    }
    let row = style[DISPLAY] == FLEX && height == (PIXELS, ROW_HEIGHT);
    // SAFETY: as above.
    if !row || unsafe { entry(window, 0) } != Some(BAR) {
        return None;
    }
    // The row holding all the others is laid out after them.
    if width.0 == FRACTION {
        BAR_LAID.set(true);
    }
    if width.0 <= FRACTION || count > MOST_CHILDREN {
        return None;
    }
    LEAF.with(|leaf| *leaf.borrow())
}

/// The name of the id `up` entries from the innermost one around what is being
/// laid out.
///
/// # Safety
///
/// `window` is a `Window` of the verified build.
unsafe fn entry<'a>(window: usize, up: usize) -> Option<&'a str> {
    let stack = window + ID_STACK.load(Relaxed);
    // SAFETY: a `SmallVec` of 32 ids: its capacity follows them, and once
    // spilled the first words are the pointer and the length.
    let word = |at: usize| unsafe { (at as *const usize).read_unaligned() };
    let capacity = word(stack + INLINE * ENTRY);
    let (data, length) = if capacity > INLINE {
        (word(stack), word(stack + 8))
    } else {
        (stack, capacity)
    };
    if length > LONGEST_STACK || up >= length {
        return None;
    }
    // SAFETY: an `ElementId` within the stack's length.
    unsafe { name_of(data + (length - 1 - up) * ENTRY) }.map(|(name, _)| name)
}

/// Whether what is being laid out is in an arrow of the title bar.
///
/// # Safety
///
/// As `entry`.
unsafe fn is_arrow(window: usize) -> bool {
    // SAFETY: as the caller promises.
    let name = |up| unsafe { entry(window, up) };
    // The icon, its button, and the bar a few ids out.
    name(1).is_some_and(|button| button.starts_with(ARROW))
        && (2..5).any(|up| name(up) == Some(BAR))
}
