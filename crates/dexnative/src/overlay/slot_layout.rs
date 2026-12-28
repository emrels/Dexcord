//! Makes room for plugins' items in two of Discord's rows: a layout node of
//! our own, added to the row, which GPUI then lays out with the rest of it.
//! Discord gets no new element, only space taken.
//!
//! In the title bar it is the row of the back and forward arrows, as the other
//! end holds Dexcord's button and Discord's own. At a message box it is the
//! row of the box's own buttons, such as the emoji one.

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
/// node and the scale. The bounds are from the root of the node's tree.
type BoundsFn = unsafe extern "system-unwind" fn(*mut [f32; 4], usize, u64, f32);
/// `Window::layout_bounds`: where the result goes, the window and the node.
/// The bounds are those in the window.
pub(super) type WindowBoundsFn =
    unsafe extern "system-unwind" fn(*mut [f32; 4], usize, u64) -> *mut [f32; 4];

/// Trampoline to the original `request_layout`.
pub(super) static REQUEST_LAYOUT: AtomicUsize = AtomicUsize::new(0);
static LAYOUT_BOUNDS: AtomicUsize = AtomicUsize::new(0);
/// Trampoline to the original `Window::layout_bounds`.
pub(super) static WINDOW_BOUNDS: AtomicUsize = AtomicUsize::new(0);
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
/// Tell our nodes from all of GPUI's: the title bar's, and a message box's.
const KEY: u64 = 0xd3c0_0000_0000_0001;
const COMPOSER_KEY: u64 = 0xd3c0_0000_0000_0002;
/// The row of a message box's buttons, by its innermost id and its height.
const COMPOSER_ROW: &str = "composer-scroller";
const COMPOSER_HEIGHT: f32 = 56.0;
/// How far out from an icon the row's id may be.
const COMPOSER_DEPTH: usize = 8;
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

/// A message box's row with our node in it, waiting to be asked where it is.
#[derive(Clone, Copy)]
struct Pending {
    key: u64,
    row: u64,
    ours: Node,
}

/// The two places room is made in.
#[derive(Clone, Copy, PartialEq)]
enum Row {
    TitleBar,
    Composer,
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
    /// The room to ask for at each message box, and the rows of this frame.
    static COMPOSER_ROOM: Cell<f32> = const { Cell::new(0.0) };
    static PENDING: RefCell<Vec<Pending>> = const { RefCell::new(Vec::new()) };
    /// The style of an icon seen at a message box. Its view may be kept from
    /// an earlier frame, so this is too: only layout reads it, and a leaf's
    /// style owns nothing that layout follows.
    static COMPOSER_LEAF: RefCell<Option<[u8; STYLE_SIZE]>> = const { RefCell::new(None) };
}

pub(super) fn install(build: &Build, base: usize, trampoline: usize, window_bounds: usize) {
    REQUEST_LAYOUT.store(trampoline, Relaxed);
    WINDOW_BOUNDS.store(window_bounds, Relaxed);
    LAYOUT_BOUNDS.store(base + build.layout_bounds, Relaxed);
    ENGINE.store(build.layout_engine, Relaxed);
    ID_STACK.store(build.id_stack, Relaxed);
}

/// Call before GPUI makes a frame of `window`, asking for `room` logical
/// pixels in its title bar and `composer` at each message box.
pub(super) fn begin_frame(window: usize, room: f32, composer: f32) {
    WINDOW.set(window);
    ROOM.set(room);
    COMPOSER_ROOM.set(composer);
    PENDING.with(|pending| pending.borrow_mut().clear());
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
    Some(sane(bounds_of(node, node.id)))
}

/// Where node `id` of the tree `node` is in lies from that tree's root.
fn bounds_of(node: Node, id: u64) -> [f32; 4] {
    let mut bounds = [0.0; 4];
    // SAFETY: published by `install`; the nodes were made in this frame by
    // the same engine.
    unsafe {
        let layout_bounds: BoundsFn = std::mem::transmute(LAYOUT_BOUNDS.load(Relaxed));
        layout_bounds(&mut bounds, node.engine, id, node.scale);
    }
    bounds
}

/// The rectangle of some bounds, if they are of something on screen.
fn sane(bounds: [f32; 4]) -> Option<Rect> {
    let [x, y, w, h] = bounds;
    let real = bounds
        .iter()
        .all(|v| v.is_finite() && (0.0..1e5).contains(v));
    (real && w > 0.0 && h > 0.0).then(|| Rect::new(x, y, w, h))
}

/// GPUI asks where a node is in the window as it prepaints its element. For a
/// message box's row, that tells where our node beside it is.
pub(super) unsafe extern "system-unwind" fn on_window_layout_bounds(
    out: *mut [f32; 4],
    window: usize,
    id: u64,
) -> *mut [f32; 4] {
    // SAFETY: published by `install` before the detour was enabled.
    let original: WindowBoundsFn = unsafe { std::mem::transmute(WINDOW_BOUNDS.load(Relaxed)) };
    // SAFETY: forwards GPUI's own arguments.
    let result = unsafe { original(out, window, id) };
    if window != WINDOW.get() {
        return result;
    }
    // A panic of ours must not unwind into Discord.
    let _ = std::panic::catch_unwind(|| {
        let found = PENDING.with(|pending| {
            let pending = pending.try_borrow().ok()?;
            pending.iter().find(|row| row.row == id).copied()
        });
        let Some(found) = found else {
            return;
        };
        // SAFETY: the original has just filled it.
        let [x, y, w, h] = unsafe { *out };
        let [row_x, row_y, ..] = bounds_of(found.ours, found.row);
        let [ours_x, ours_y, ours_w, ours_h] = bounds_of(found.ours, found.ours.id);
        let room = sane([x + ours_x - row_x, y + ours_y - row_y, ours_w, ours_h]);
        if let (Some(row), Some(room)) = (sane([x, y, w, h]), room) {
            super::place_composer(found.key, row, room);
        }
    });
    result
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
    let window = WINDOW.get();
    let (room, composer) = (ROOM.get(), COMPOSER_ROOM.get());
    let wanted =
        (room > 0.0 || composer > 0.0) && window != 0 && engine == window + ENGINE.load(Relaxed);
    if wanted {
        // A panic of ours must not unwind into Discord.
        let row = std::panic::catch_unwind(|| {
            // SAFETY: `style` is a whole `Style`, and `window` the window
            // whose engine this is.
            unsafe { look_at(window, style, count) }
        });
        if let Ok(Some((row, mut leaf))) = row {
            let (width, node_key, free) = match row {
                Row::TitleBar => (room, KEY, NODE.get().is_none()),
                // Each box its own: GPUI's layout keeps nodes by their key.
                Row::Composer => (composer, key ^ COMPOSER_KEY, true),
            };
            if width > 0.0 && free {
                for at in [WIDTH, MIN_WIDTH] {
                    leaf[at..at + 4].copy_from_slice(&PIXELS.to_le_bytes());
                    leaf[at + 4..at + 8].copy_from_slice(&width.to_le_bytes());
                }
                // Ours is filled in place so that a panic leaves GPUI's call
                // as it was.
                let mut with_ours = [0u64; MOST_CHILDREN + 1];
                // SAFETY: a childless node with a style GPUI made.
                let id = unsafe {
                    original(
                        engine,
                        node_key,
                        leaf.as_ptr(),
                        rem,
                        scale,
                        with_ours.as_ptr(),
                        0,
                    )
                };
                // SAFETY: GPUI passes `count` children, at most `MOST_CHILDREN`.
                unsafe {
                    std::ptr::copy_nonoverlapping(children, with_ours.as_mut_ptr(), count);
                }
                with_ours[count] = id;
                // SAFETY: GPUI's arguments with one more child.
                let parent = unsafe {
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
                let ours = Node { engine, id, scale };
                match row {
                    Row::TitleBar => NODE.set(Some(ours)),
                    Row::Composer => PENDING.with(|pending| {
                        if let Ok(mut pending) = pending.try_borrow_mut() {
                            pending.push(Pending {
                                key,
                                row: parent,
                                ours,
                            });
                        }
                    }),
                }
                return parent;
            }
        }
    }
    // SAFETY: forwards GPUI's own arguments.
    unsafe { original(engine, key, style, rem, scale, children, count) }
}

/// Look at one layout request. For a row to make room in, returns which it is
/// and the style to make our node from.
///
/// # Safety
///
/// `style` is a `Style` and `window` a `Window` of the verified build.
unsafe fn look_at(
    window: usize,
    style: *const u8,
    count: usize,
) -> Option<(Row, [u8; STYLE_SIZE])> {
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
        if !small {
            return None;
        }
        // SAFETY: the window's id stack.
        if unsafe { is_arrow(window) } {
            LEAF.with(|leaf| *leaf.borrow_mut() = Some(*style));
        // SAFETY: as above.
        } else if unsafe { is_in_composer(window) } {
            COMPOSER_LEAF.with(|leaf| *leaf.borrow_mut() = Some(*style));
        }
        return None;
    }
    if style[DISPLAY] != FLEX {
        return None;
    }
    // SAFETY: as above.
    let name = unsafe { entry(window, 0) };
    if name == Some(COMPOSER_ROW) {
        let row =
            height == (PIXELS, COMPOSER_HEIGHT) && width.0 > FRACTION && count <= MOST_CHILDREN;
        return row
            .then(|| COMPOSER_LEAF.with(|leaf| *leaf.borrow()))
            .flatten()
            .map(|leaf| (Row::Composer, leaf));
    }
    if height != (PIXELS, ROW_HEIGHT) || name != Some(BAR) {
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
        .map(|leaf| (Row::TitleBar, leaf))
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

/// Whether what is being laid out is in the message box's buttons or beside
/// them.
///
/// # Safety
///
/// As `entry`.
unsafe fn is_in_composer(window: usize) -> bool {
    // SAFETY: as the caller promises.
    (0..COMPOSER_DEPTH).any(|up| unsafe { entry(window, up) } == Some(COMPOSER_ROW))
}
