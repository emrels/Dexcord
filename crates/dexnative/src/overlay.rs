//! Draws the management menu from inside Discord: entry detours capture and
//! extend each GPUI frame, and a window subclass feeds it the mouse.

mod input;
mod paint;
mod retheme;
mod scenes;
mod slot_layout;
mod styles;
mod window;

use crate::audio;
use crate::builds::Build;
use crate::ui::composer::Composers;
use crate::ui::frame::FrameExtent;
use crate::ui::menu::{Menu, MenuAction};
use crate::ui::panels::Panels;
use crate::ui::popup::Popups;
use crate::ui::quad::Rect;
use crate::ui::slots::Slots;
use crate::ui::text::TextPainter;
use crate::ui::titlebar::TitleBar;
use dexcore::scene::SlotPlace;
use dexcore::{DexError, DexResult};
use input::window_proc;
use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use retheme::{forward, turn_theme};
use retour::RawDetour;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
use window::{client_size, main_window, scale};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub use retheme::set_theme;
pub use scenes::{set_scenes, take_presses, wait_for_press};
pub use window::has_window;

type ActionHandler = Box<dyn Fn(&MenuAction) + Send>;
type InsertFn = unsafe extern "system-unwind" fn(usize, *const u8) -> usize;
type PushFn = unsafe extern "system-unwind" fn(usize, *const u8, u32) -> usize;
type SetDirtyFn = unsafe extern "system-unwind" fn(usize, usize);
type DrawFn = unsafe extern "system-unwind" fn(
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
) -> usize;

struct State {
    menu: Menu,
    panels: Panels,
    slots: Slots,
    /// Plugins' items at the message boxes, and where they can be pressed.
    composer: Slots,
    composer_reach: Vec<Rect>,
    popups: Popups,
    /// Nothing lay over plugins' title bar items in the last frame.
    items_reachable: bool,
    text: TextPainter,
    on_action: ActionHandler,
    last_frame: Instant,
    /// The menu took a left button press whose release is still to come.
    pressed: bool,
    /// The release of another button whose press closed a plugin's menu.
    swallowed: Option<u32>,
}

static STATE: OnceCell<Mutex<State>> = OnceCell::new();
static DETOURS: OnceCell<[RawDetour; 7]> = OnceCell::new();
static INSERT: AtomicUsize = AtomicUsize::new(0);
static PUSH: AtomicUsize = AtomicUsize::new(0);
static DRAW_ROOTS: AtomicUsize = AtomicUsize::new(0);
static FORCE_FRAME: AtomicU32 = AtomicU32::new(0);
static WINDOW_DRAW: AtomicUsize = AtomicUsize::new(0);
static SET_DIRTY: AtomicUsize = AtomicUsize::new(0);
static INVALIDATOR: AtomicUsize = AtomicUsize::new(0);
/// Our own message that enables the detours on the window's thread.
static ENABLE: AtomicU32 = AtomicU32::new(0);
/// Set while a frame is drawn: whether it got the menu, and whether the menu
/// is still animating.
static PAINTED: AtomicBool = AtomicBool::new(false);
static MOVING: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Bits of the `f32` display scale of the frame being drawn.
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);
static ORIGINAL_PROC: AtomicIsize = AtomicIsize::new(0);
/// Set while a frame is painted, and what it has shown so far.
static PAINTING: AtomicBool = AtomicBool::new(false);
static SCENE: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    /// How far the frame being painted reaches.
    static EXTENT: Cell<FrameExtent> = Cell::default();
    /// What the frame being painted shows of the title bar.
    static TITLE_BAR: Cell<TitleBar> = Cell::default();
    /// The message boxes with room for plugins' items.
    static COMPOSERS: RefCell<Composers> = RefCell::default();
    /// The layer to file what is being inserted under, in place of the one
    /// GPUI picked.
    static LAYER: Cell<Option<u32>> = const { Cell::new(None) };
    /// Where the frame being drawn made room for plugins' items, if it laid
    /// the title bar out.
    static ROOM: Cell<Option<Option<Rect>>> = const { Cell::new(None) };
    /// What plugins' items covered in the last frame, in logical pixels.
    static ITEMS: Cell<Rect> = const { Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)) };
    /// The width of that room, in logical pixels.
    static WIDTH: Cell<f32> = const { Cell::new(0.0) };
    /// The width of the room asked for at each message box.
    static COMPOSER_WIDTH: Cell<f32> = const { Cell::new(0.0) };
}

/// Note where a message box's row and the room in it are.
fn place_composer(key: u64, row: Rect, room: Rect) {
    COMPOSERS.with(|composers| {
        if let Ok(mut composers) = composers.try_borrow_mut() {
            composers.place(key, row, room);
        }
    });
}

fn failed(message: impl std::fmt::Display) -> DexError {
    DexError::GpuiFfi {
        message: message.to_string(),
    }
}

/// Start drawing `menu` in this process, which must be the verified `build`.
pub fn install(
    build: &'static Build,
    menu: Menu,
    text: TextPainter,
    on_action: impl Fn(&MenuAction) + Send + 'static,
) -> DexResult<()> {
    let window = main_window().ok_or_else(|| failed("Discord window not found"))?;
    // SAFETY: a null name asks for the executable of the current process.
    let module = unsafe { GetModuleHandleW(PCWSTR::null()) }.map_err(failed)?;
    let base = module.0 as usize;
    let draw_roots = base + build.draw_roots;
    let insert = base + build.insert_primitive;

    let push = base + build.push_primitive;
    let window_draw = base + build.window_draw;
    let set_dirty = base + build.set_dirty;
    let compute_style = base + build.compute_style;
    let request_layout = base + build.request_layout;
    let layout_bounds = base + build.layout_bounds;
    let window_bounds = base + build.window_layout_bounds;

    for (address, expected) in [
        (draw_roots, build.draw_roots_prologue),
        (insert, build.insert_prologue),
        (push, build.push_prologue),
        (window_draw, build.window_draw_prologue),
        (set_dirty, build.set_dirty_prologue),
        (compute_style, build.compute_style_prologue),
        (request_layout, build.request_layout_prologue),
        (layout_bounds, build.layout_bounds_prologue),
        (window_bounds, build.window_layout_bounds_prologue),
    ] {
        // SAFETY: the address lies in the code of the hash-verified executable.
        let actual = unsafe { std::slice::from_raw_parts(address as *const u8, expected.len()) };
        if actual != expected {
            return Err(failed("function prologue differs; already patched?"));
        }
    }

    audio::prepare();
    STATE
        .set(Mutex::new(State {
            menu,
            panels: Panels::default(),
            slots: Slots::default(),
            composer: Slots::new(SlotPlace::Composer),
            composer_reach: Vec::new(),
            popups: Popups::default(),
            items_reachable: false,
            text,
            on_action: Box::new(on_action),
            last_frame: Instant::now(),
            pressed: false,
            swallowed: None,
        }))
        .map_err(|_| failed("menu already installed"))?;
    WINDOW.store(window.0 as isize, Relaxed);
    FORCE_FRAME.store(build.force_frame, Relaxed);
    SET_DIRTY.store(set_dirty, Relaxed);
    INVALIDATOR.store(build.invalidator, Relaxed);
    styles::ELEMENT_ID.store(build.element_id, Relaxed);
    styles::IMAGE[0].store(base, Relaxed);
    styles::IMAGE[1].store(base + image_size(base), Relaxed);

    // SAFETY: every target is verified function entries and each replacement
    // has the target's calling convention and arguments.
    let detours = unsafe {
        let insert_detour = RawDetour::new(insert as *const (), on_insert as InsertFn as *const ())
            .map_err(failed)?;
        let push_detour =
            RawDetour::new(push as *const (), on_push as PushFn as *const ()).map_err(failed)?;
        let roots_detour = RawDetour::new(
            draw_roots as *const (),
            on_draw_roots as DrawFn as *const (),
        )
        .map_err(failed)?;
        let window_detour = RawDetour::new(
            window_draw as *const (),
            on_window_draw as DrawFn as *const (),
        )
        .map_err(failed)?;
        let style_detour = RawDetour::new(
            compute_style as *const (),
            styles::on_compute_style as DrawFn as *const (),
        )
        .map_err(failed)?;
        styles::COMPUTE_STYLE.store(style_detour.trampoline() as *const () as usize, Relaxed);
        let layout_detour = RawDetour::new(
            request_layout as *const (),
            slot_layout::on_request_layout as slot_layout::RequestFn as *const (),
        )
        .map_err(failed)?;
        let bounds_detour = RawDetour::new(
            window_bounds as *const (),
            slot_layout::on_window_layout_bounds as slot_layout::WindowBoundsFn as *const (),
        )
        .map_err(failed)?;
        slot_layout::install(
            build,
            base,
            layout_detour.trampoline() as *const () as usize,
            bounds_detour.trampoline() as *const () as usize,
        );
        WINDOW_DRAW.store(window_detour.trampoline() as *const () as usize, Relaxed);
        INSERT.store(insert_detour.trampoline() as *const () as usize, Relaxed);
        PUSH.store(push_detour.trampoline() as *const () as usize, Relaxed);
        DRAW_ROOTS.store(roots_detour.trampoline() as *const () as usize, Relaxed);
        [
            insert_detour,
            push_detour,
            roots_detour,
            window_detour,
            style_detour,
            layout_detour,
            bounds_detour,
        ]
    };
    DETOURS.get_or_init(|| detours);
    // SAFETY: the string is a valid, terminated UTF-16 literal.
    let enable = unsafe { RegisterWindowMessageW(w!("Dexcord.EnableDetours")) };
    ENABLE.store(enable, Relaxed);

    // SAFETY: `window` belongs to this process and the previous procedure is
    // stored before ours can be called.
    unsafe {
        ORIGINAL_PROC.store(GetWindowLongPtrW(window, GWLP_WNDPROC), Relaxed);
        SetWindowLongPtrW(
            window,
            GWLP_WNDPROC,
            window_proc as WNDPROC_PTR as usize as isize,
        );
    }
    // Patching a function another thread is executing can crash it, so the
    // detours are enabled by the thread that runs them, between two messages.
    // SAFETY: `window` is a window of this process.
    let enabled = unsafe { SendMessageW(window, enable, WPARAM(0), LPARAM(0)) };
    if enabled.0 != 1 {
        return Err(failed("could not patch the draw functions"));
    }
    request_frame();
    Ok(())
}

/// `SizeOfImage` of the module loaded at `base`.
fn image_size(base: usize) -> usize {
    // SAFETY: `base` is the loaded executable, which starts with its headers.
    let headers = unsafe { ((base + 0x3c) as *const u32).read_unaligned() } as usize;
    // SAFETY: as above; the field lies in the optional header of a PE64 image.
    unsafe { ((base + headers + 0x50) as *const u32).read_unaligned() as usize }
}

#[allow(non_camel_case_types)]
type WNDPROC_PTR = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

unsafe extern "system-unwind" fn on_insert(scene: usize, primitive: *const u8) -> usize {
    // GPUI replays cached views by their position in the frame: every
    // primitive must go through, and nothing of ours may go in between.
    if PAINTING.load(Relaxed) {
        // SAFETY: GPUI passes a whole primitive, which starts with its kind;
        // every offset read lies inside it.
        let kind = unsafe { primitive.cast::<u32>().read_unaligned() };
        // SAFETY: as above.
        let field = |at: usize| unsafe { primitive.add(at).cast::<f32>().read_unaligned() };
        SCENE.store(scene, Relaxed);
        let mut extent = EXTENT.get();
        extent.observe(kind, field);
        EXTENT.set(extent);
        let mut bar = TITLE_BAR.get();
        bar.observe(kind, field);
        TITLE_BAR.set(bar);
        COMPOSERS.with(|composers| {
            if let Ok(mut composers) = composers.try_borrow_mut() {
                composers.observe(kind, field);
            }
        });
    }
    // SAFETY: forwards GPUI's own arguments.
    unsafe { forward(scene, primitive) }
}

/// Sees every primitive with the layer GPUI sorts it by.
unsafe extern "system-unwind" fn on_push(scene: usize, primitive: *const u8, order: u32) -> usize {
    if PAINTING.load(Relaxed) {
        // SAFETY: GPUI passes a primitive laid out as `insert_primitive`
        // takes it; every offset read lies inside its kind.
        let kind = unsafe { primitive.cast::<u32>().read_unaligned() };
        // SAFETY: as above.
        let field = |at: usize| unsafe { primitive.add(at).cast::<f32>().read_unaligned() };
        let mut bar = TITLE_BAR.get();
        bar.filed(kind, order, field);
        TITLE_BAR.set(bar);
        COMPOSERS.with(|composers| {
            if let Ok(mut composers) = composers.try_borrow_mut() {
                composers.filed(kind, order, field);
            }
        });
    }
    let order = LAYER.get().unwrap_or(order);
    // SAFETY: published by `install` before the detour was enabled.
    let original: PushFn = unsafe { std::mem::transmute(PUSH.load(Relaxed)) };
    // SAFETY: forwards GPUI's own arguments.
    unsafe { original(scene, primitive, order) }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system-unwind" fn on_draw_roots(
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    e: usize,
    f: usize,
    g: usize,
    h: usize,
) -> usize {
    SCENE.store(0, Relaxed);
    EXTENT.take();
    if let Some((width, _)) = client_size() {
        let scale = scale();
        SCALE.store(scale.to_bits(), Relaxed);
        let button = Menu::button_in(width / scale).scaled(scale);
        let bar = TitleBar::new(width, button).with_scale(scale);
        TITLE_BAR.set(bar.with_items(ITEMS.get().scaled(scale)));
        COMPOSERS.with(|composers| {
            if let Ok(mut composers) = composers.try_borrow_mut() {
                composers.begin(scale);
            }
        });
    }
    // A panic of ours must not unwind into Discord.
    let _ = std::panic::catch_unwind(turn_theme);
    PAINTING.store(true, Relaxed);
    // SAFETY: published by `install` before the detour was enabled.
    let original: DrawFn = unsafe { std::mem::transmute(DRAW_ROOTS.load(Relaxed)) };
    // SAFETY: forwards GPUI's own register and stack arguments.
    let result = unsafe { original(a, b, c, d, e, f, g, h) };
    PAINTING.store(false, Relaxed);
    ROOM.set(std::panic::catch_unwind(slot_layout::take_room).unwrap_or_default());
    // A panic of ours must not unwind into Discord.
    let _ = std::panic::catch_unwind(paint::paint_frame);
    result
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system-unwind" fn on_window_draw(
    window: usize,
    b: usize,
    c: usize,
    d: usize,
    e: usize,
    f: usize,
    g: usize,
    h: usize,
) -> usize {
    PAINTED.store(false, Relaxed);
    // SAFETY: published by `install` before the detour was enabled.
    let original: DrawFn = unsafe { std::mem::transmute(WINDOW_DRAW.load(Relaxed)) };
    // A panic of ours must not unwind into Discord.
    let _ = std::panic::catch_unwind(styles::begin_frame);
    let _ = std::panic::catch_unwind(|| paint::begin_slots(window));
    // SAFETY: forwards GPUI's own register and stack arguments.
    let result = unsafe { original(window, b, c, d, e, f, g, h) };
    // Only now, after GPUI has cleared the flag for the finished frame. The
    // window pointer is never kept: it is only known to be alive here.
    if PAINTED.load(Relaxed) && MOVING.load(Relaxed) {
        mark_dirty(window);
    }
    result
}

fn mark_dirty(window: usize) {
    // SAFETY: `window` is the live `Window` last drawn for the main window, and
    // its invalidator pointer is at the verified offset.
    let invalidator =
        unsafe { *((window + INVALIDATOR.load(Relaxed)) as *const *const u8) } as usize;
    // SAFETY: the borrow flag of the invalidator's `RefCell`.
    let borrowed = unsafe { *((invalidator + 0x10) as *const usize) };
    if borrowed != 0 {
        return;
    }
    // SAFETY: published by `install`; this is the thread that draws the window.
    let set_dirty: SetDirtyFn = unsafe { std::mem::transmute(SET_DIRTY.load(Relaxed)) };
    // SAFETY: the invalidator is not borrowed.
    unsafe { set_dirty(invalidator, 1) };
}

/// Ask for a from-scratch frame of the main window; the frames of an
/// animation it starts are cheap ones.
fn request_frame() {
    let window = HWND(WINDOW.load(Relaxed) as *mut _);
    // SAFETY: posting to a window of this process; failure only skips a frame.
    let _ = unsafe { PostMessageW(window, FORCE_FRAME.load(Relaxed), WPARAM(0), LPARAM(0)) };
}
