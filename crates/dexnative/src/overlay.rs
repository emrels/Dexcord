//! Draws the management menu from inside Discord: entry detours capture and
//! extend each GPUI frame, and a window subclass feeds it the mouse.

mod input;
mod scenes;
mod window;

use crate::audio;
use crate::builds::Build;
use crate::ui::frame::FrameExtent;
use crate::ui::menu::{Menu, MenuAction};
use crate::ui::panels::Panels;
use crate::ui::quad::{Primitive, Quad, Rect};
use crate::ui::text::TextPainter;
use crate::ui::theme::{Theme, QUAD_SIZE};
use crate::ui::titlebar::TitleBar;
use dexcore::{DexError, DexResult};
use input::window_proc;
use once_cell::sync::OnceCell;
use parking_lot::{Mutex, RwLock};
use retour::RawDetour;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use window::{client_size, main_window, scale};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub use scenes::{set_scenes, take_presses};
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
    text: TextPainter,
    on_action: ActionHandler,
    last_frame: Instant,
    /// The menu took a left button press whose release is still to come.
    pressed: bool,
}

static STATE: OnceCell<Mutex<State>> = OnceCell::new();
static THEME: RwLock<Option<Theme>> = RwLock::new(None);
/// The themes being changed from and to.
static CHANGE: Mutex<Option<(Theme, Theme)>> = Mutex::new(None);
/// Bits of the `f32` saying how far the menu is through that change.
static CHANGED: AtomicU32 = AtomicU32::new(0x3f80_0000);
static DETOURS: OnceCell<[RawDetour; 4]> = OnceCell::new();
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
    /// The layer to file what is being inserted under, in place of the one
    /// GPUI picked.
    static LAYER: Cell<Option<u32>> = const { Cell::new(None) };
}

fn failed(message: impl std::fmt::Display) -> DexError {
    DexError::GpuiFfi {
        message: message.to_string(),
    }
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
    std::thread::spawn(|| {
        for _ in 0..300 {
            std::thread::sleep(Duration::from_millis(16));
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
fn turn_theme() {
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

    for (address, expected) in [
        (draw_roots, build.draw_roots_prologue),
        (insert, build.insert_prologue),
        (push, build.push_prologue),
        (window_draw, build.window_draw_prologue),
        (set_dirty, build.set_dirty_prologue),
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
            text,
            on_action: Box::new(on_action),
            last_frame: Instant::now(),
            pressed: false,
        }))
        .map_err(|_| failed("menu already installed"))?;
    WINDOW.store(window.0 as isize, Relaxed);
    FORCE_FRAME.store(build.force_frame, Relaxed);
    SET_DIRTY.store(set_dirty, Relaxed);
    INVALIDATOR.store(build.invalidator, Relaxed);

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
        WINDOW_DRAW.store(window_detour.trampoline() as *const () as usize, Relaxed);
        INSERT.store(insert_detour.trampoline() as *const () as usize, Relaxed);
        PUSH.store(push_detour.trampoline() as *const () as usize, Relaxed);
        DRAW_ROOTS.store(roots_detour.trampoline() as *const () as usize, Relaxed);
        [insert_detour, push_detour, roots_detour, window_detour]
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
    }
    let order = LAYER.get().unwrap_or(order);
    // SAFETY: published by `install` before the detour was enabled.
    let original: PushFn = unsafe { std::mem::transmute(PUSH.load(Relaxed)) };
    // SAFETY: forwards GPUI's own arguments.
    unsafe { original(scene, primitive, order) }
}

/// Hand a primitive of Discord's to GPUI, recolored if a theme says so.
unsafe fn forward(scene: usize, primitive: *const u8) -> usize {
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
        TITLE_BAR.set(TitleBar::new(width, button).with_scale(scale));
    }
    // A panic of ours must not unwind into Discord.
    let _ = std::panic::catch_unwind(turn_theme);
    PAINTING.store(true, Relaxed);
    // SAFETY: published by `install` before the detour was enabled.
    let original: DrawFn = unsafe { std::mem::transmute(DRAW_ROOTS.load(Relaxed)) };
    // SAFETY: forwards GPUI's own register and stack arguments.
    let result = unsafe { original(a, b, c, d, e, f, g, h) };
    PAINTING.store(false, Relaxed);
    // A panic of ours must not unwind into Discord.
    let _ = std::panic::catch_unwind(paint_frame);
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
    // SAFETY: forwards GPUI's own register and stack arguments.
    let result = unsafe { original(window, b, c, d, e, f, g, h) };
    // Only now, after GPUI has cleared the flag for the finished frame. The
    // window pointer is never kept: it is only known to be alive here.
    if PAINTED.load(Relaxed) && MOVING.load(Relaxed) {
        mark_dirty(window);
    }
    result
}

/// Append the menu to the frame just drawn, if it is the main window's.
fn paint_frame() {
    let scene = SCENE.load(Relaxed);
    let Some((width, height)) = client_size() else {
        return;
    };
    if scene == 0 || !EXTENT.get().fills(width) {
        return;
    }
    let Some(mut state) = STATE.get().and_then(Mutex::try_lock) else {
        return;
    };

    let now = Instant::now();
    let elapsed = now.duration_since(state.last_frame).as_secs_f32();
    state.last_frame = now;
    // An animation that has just begun has not been running for however long
    // ago the last frame was.
    let longest = if MOVING.load(Relaxed) {
        1.0 / 30.0
    } else {
        1.0 / 240.0
    };
    let moving = state.menu.tick(elapsed.min(longest));
    let changed = state.menu.theme_change().unwrap_or(1.0);
    CHANGED.store(changed.to_bits(), Relaxed);

    let State {
        menu, panels, text, ..
    } = &mut *state;
    // The menu is laid out in logical pixels, like the rest of Discord.
    let scale = scale();
    text.set_scale(scale);
    menu.set_viewport(width / scale, height / scale);
    let bar = TITLE_BAR.get();
    menu.set_title_bar(bar.shown());
    menu.set_reachable(bar.reachable());
    scenes::refresh(panels);
    panels.set_viewport(width / scale, height / scale);
    let mut quads: Vec<Quad> = Vec::new();
    // The menu goes on top of the plugins' panels.
    panels.paint(text, &mut quads);
    let under = quads.len();
    menu.paint(text, &mut quads);
    // The closed button is an item of the title bar; an open menu is on top.
    let layer = bar.layer().filter(|_| menu.is_only_a_button());
    drop(state);

    let mask = Rect::new(0.0, 0.0, width, height);
    // SAFETY: published by `install`.
    let insert: InsertFn = unsafe { std::mem::transmute(INSERT.load(Relaxed)) };
    for (index, quad) in quads.iter().enumerate() {
        LAYER.set(layer.filter(|_| index >= under));
        let primitive: Primitive = quad.scaled(scale).to_primitive(mask);
        // SAFETY: `scene` received primitives during this frame and the value
        // has the verified quad layout.
        unsafe { insert(scene, primitive.0.as_ptr()) };
    }
    LAYER.set(None);
    PAINTED.store(true, Relaxed);
    MOVING.store(moving, Relaxed);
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
