//! Draws the management menu from inside Discord: entry detours capture and
//! extend each GPUI frame, and a window subclass feeds it the mouse.

use crate::audio;
use crate::builds::Build;
use crate::ui::menu::{Menu, MenuAction};
use crate::ui::quad::{Primitive, Quad, Rect};
use crate::ui::text::TextPainter;
use crate::ui::theme::{Theme, QUAD_SIZE};
use crate::ui::titlebar::TitleBar;
use dexcore::{DexError, DexResult};
use once_cell::sync::OnceCell;
use parking_lot::{Mutex, RwLock};
use retour::RawDetour;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, TRUE, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Smallest client area taken to be Discord's main window.
const MIN_WIDTH: i32 = 800;
const MIN_HEIGHT: i32 = 450;

type ActionHandler = Box<dyn Fn(&MenuAction) + Send>;
type InsertFn = unsafe extern "system-unwind" fn(usize, *const u8) -> usize;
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
    text: TextPainter,
    on_action: ActionHandler,
    last_frame: Instant,
    /// The menu took a left button press whose release is still to come.
    pressed: bool,
}

static STATE: OnceCell<Mutex<State>> = OnceCell::new();
static THEME: RwLock<Option<Theme>> = RwLock::new(None);
static DETOURS: OnceCell<[RawDetour; 3]> = OnceCell::new();
static INSERT: AtomicUsize = AtomicUsize::new(0);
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
static ORIGINAL_PROC: AtomicIsize = AtomicIsize::new(0);
/// Set while a frame is painted, and what it has shown so far.
static PAINTING: AtomicBool = AtomicBool::new(false);
static SCENE: AtomicUsize = AtomicUsize::new(0);
static FRAME_RIGHT: AtomicU32 = AtomicU32::new(0);
thread_local! {
    /// What the frame being painted shows of the title bar.
    static TITLE_BAR: Cell<TitleBar> = Cell::default();
    /// The closed menu's button, ready to go into that bar.
    static BAR_BUTTON: RefCell<Vec<Primitive>> = const { RefCell::new(Vec::new()) };
}
/// Where the content mask of our bar button starts: no element of Discord's
/// begins at such a fraction, so a replay of the button can be told apart.
const OWN_MASK: f32 = -1.0 / 64.0;

fn failed(message: impl std::fmt::Display) -> DexError {
    DexError::GpuiFfi {
        message: message.to_string(),
    }
}

/// Recolor what Discord draws with `theme` from the next full redraw on. A
/// theme without any replacement leaves Discord as it is.
pub fn set_theme(theme: Theme) {
    let changes = theme.surface.is_some() || theme.accent.is_some();
    *THEME.write() = changes.then_some(theme);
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

    let window_draw = base + build.window_draw;
    let set_dirty = base + build.set_dirty;

    for (address, expected) in [
        (draw_roots, build.draw_roots_prologue),
        (insert, build.insert_prologue),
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

    // SAFETY: both targets are verified function entries and each replacement
    // has the target's calling convention and arguments.
    let detours = unsafe {
        let insert_detour = RawDetour::new(insert as *const (), on_insert as InsertFn as *const ())
            .map_err(failed)?;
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
        DRAW_ROOTS.store(roots_detour.trampoline() as *const () as usize, Relaxed);
        [insert_detour, roots_detour, window_detour]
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
    let mut bar_appeared = false;
    if PAINTING.load(Relaxed) {
        // SAFETY: GPUI passes a whole primitive, which starts with its kind;
        // every offset read lies inside it.
        let kind = unsafe { primitive.cast::<u32>().read_unaligned() };
        // SAFETY: as above.
        let field = |at: usize| unsafe { primitive.add(at).cast::<f32>().read_unaligned() };
        // A frame GPUI takes from its cache repeats the button painted into
        // the last one; a fresh one is painted below, so drop the old.
        let mask = if kind == 2 { 0x30 } else { 0x20 };
        if field(mask) == OWN_MASK && field(mask + 4) == OWN_MASK {
            return 0;
        }
        SCENE.store(scene, Relaxed);
        // SAFETY: GPUI passes a whole primitive; its content mask starts at 0x20.
        let (x, w) = unsafe {
            (
                primitive.add(0x20).cast::<f32>().read_unaligned(),
                primitive.add(0x28).cast::<f32>().read_unaligned(),
            )
        };
        let right = x + w;
        if right > f32::from_bits(FRAME_RIGHT.load(Relaxed)) {
            FRAME_RIGHT.store(right.to_bits(), Relaxed);
        }
        let mut bar = TITLE_BAR.get();
        bar_appeared = bar.observe(kind, field);
        TITLE_BAR.set(bar);
    }
    // SAFETY: forwards GPUI's own arguments.
    let result = unsafe { forward(scene, primitive) };
    if bar_appeared {
        BAR_BUTTON.with_borrow(|button| {
            // SAFETY: published by `install`; this is the scene being painted
            // and each value has the verified primitive layout.
            let insert: InsertFn = unsafe { std::mem::transmute(INSERT.load(Relaxed)) };
            for primitive in button {
                unsafe { insert(scene, primitive.0.as_ptr()) };
            }
        });
    }
    result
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
        theme.apply(&mut *copy.as_mut_ptr().cast::<[u8; QUAD_SIZE]>());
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
    FRAME_RIGHT.store(0, Relaxed);
    if let Some((width, height)) = client_size() {
        TITLE_BAR.set(TitleBar::new(width, Menu::button_in(width)));
        let _ = std::panic::catch_unwind(|| prepare_button(width, height));
    }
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

/// Draw the bar button for the frame about to be painted.
fn prepare_button(width: f32, height: f32) {
    let Some(mut state) = STATE.get().and_then(Mutex::try_lock) else {
        return;
    };
    let State { menu, text, .. } = &mut *state;
    menu.set_viewport(width, height);
    let mut quads = Vec::new();
    menu.paint_in_bar(text, &mut quads);
    let mask = Rect::new(OWN_MASK, OWN_MASK, width - OWN_MASK, height - OWN_MASK);
    BAR_BUTTON.set(quads.iter().map(|quad| quad.to_primitive(mask)).collect());
}

/// Append the menu to the frame just drawn, if it is the main window's.
fn paint_frame() {
    let scene = SCENE.load(Relaxed);
    let Some((width, height)) = client_size() else {
        return;
    };
    let seen = f32::from_bits(FRAME_RIGHT.load(Relaxed));
    if scene == 0 || (seen - width).abs() > 2.0 {
        return;
    }
    let Some(mut state) = STATE.get().and_then(Mutex::try_lock) else {
        return;
    };

    let now = Instant::now();
    let elapsed = now.duration_since(state.last_frame).as_secs_f32();
    state.last_frame = now;
    let moving = state.menu.tick(elapsed.min(1.0 / 30.0));

    let State { menu, text, .. } = &mut *state;
    menu.set_viewport(width, height);
    menu.set_title_bar(TITLE_BAR.get().shown());
    let mut quads: Vec<Quad> = Vec::new();
    menu.paint(text, &mut quads);
    drop(state);

    let mask = Rect::new(0.0, 0.0, width, height);
    // SAFETY: published by `install`.
    let insert: InsertFn = unsafe { std::mem::transmute(INSERT.load(Relaxed)) };
    for quad in &quads {
        let primitive: Primitive = quad.to_primitive(mask);
        // SAFETY: `scene` received primitives during this frame and the value
        // has the verified quad layout.
        unsafe { insert(scene, primitive.0.as_ptr()) };
    }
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

fn client_size() -> Option<(f32, f32)> {
    let window = HWND(WINDOW.load(Relaxed) as *mut _);
    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid output location.
    unsafe { GetClientRect(window, &mut rect) }.ok()?;
    Some((rect.right as f32, rect.bottom as f32))
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let enable = ENABLE.load(Relaxed);
    if enable != 0 && message == enable {
        let enabled = DETOURS.get().is_some_and(|detours| {
            // SAFETY: the trampolines are published, so the hooks may run at
            // once; this thread is not inside either function's first bytes.
            detours
                .iter()
                .all(|detour| unsafe { detour.enable() }.is_ok())
        });
        watch_keys();
        return LRESULT(isize::from(enabled));
    }
    let handled = std::panic::catch_unwind(|| handle_message(window, message, wparam, lparam));
    let lparam = match handled {
        Ok(Handled::Consumed(result)) => return LRESULT(result),
        Ok(Handled::Forward(lparam)) => lparam,
        Err(_) => lparam,
    };
    // SAFETY: the stored value is the window's previous procedure.
    let original: WNDPROC = unsafe { std::mem::transmute(ORIGINAL_PROC.load(Relaxed)) };
    // SAFETY: forwards the message to that procedure.
    unsafe { CallWindowProcW(original, window, message, wparam, lparam) }
}

/// GPUI takes key presses out of the message loop before the window procedure
/// sees them, so the open menu takes them as they leave the queue.
fn watch_keys() {
    // SAFETY: a hook on the calling thread only, with a procedure that lives as
    // long as the process. Without it the menu still closes with the mouse.
    let hooked =
        unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(on_queued), None, GetCurrentThreadId()) };
    if let Err(e) = hooked {
        tracing::warn!("Keys will reach Discord behind the open menu: {e}");
    }
}

unsafe extern "system" fn on_queued(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam.0 == PM_REMOVE.0 as usize {
        // SAFETY: Windows passes the message being retrieved, which a hook may
        // rewrite.
        let message = unsafe { &mut *(lparam.0 as *mut MSG) };
        if message.hwnd.0 as isize == WINDOW.load(Relaxed) {
            let (kind, key) = (message.message, message.wParam.0);
            if std::panic::catch_unwind(|| take_key(kind, key)).unwrap_or(false) {
                // Nothing is typed either: characters come from the key press.
                message.message = WM_NULL;
            }
        }
    }
    // SAFETY: forwards the hook's own arguments.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Whether the menu keeps this key message from Discord; `Esc` closes it.
fn take_key(message: u32, key: usize) -> bool {
    let Some(mut state) = STATE.get().and_then(Mutex::try_lock) else {
        return false;
    };
    if !state.menu.takes_key(message, key) {
        return false;
    }
    if message == WM_KEYDOWN && key == usize::from(VK_ESCAPE.0) {
        state.menu.close();
        request_frame();
    }
    true
}

enum Handled {
    Consumed(isize),
    Forward(LPARAM),
}

fn point_of(lparam: LPARAM) -> (i32, i32) {
    let packed = lparam.0 as u32;
    (
        i32::from(packed as u16 as i16),
        i32::from((packed >> 16) as u16 as i16),
    )
}

fn handle_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Handled {
    let pointer = matches!(
        message,
        WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_RBUTTONDOWN
            | WM_RBUTTONUP
            | WM_MBUTTONDOWN
            | WM_XBUTTONDOWN
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
            | WM_NCHITTEST
    );
    let forward = Handled::Forward(lparam);
    if !pointer {
        return forward;
    }
    let (mut x, mut y) = point_of(lparam);
    if matches!(message, WM_NCHITTEST | WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
        // These carry screen coordinates.
        let mut point = POINT { x, y };
        // SAFETY: `point` is a valid in/out location.
        let _ = unsafe { ScreenToClient(window, &mut point) };
        (x, y) = (point.x, point.y);
    }
    let (x, y) = (x as f32, y as f32);
    let Some((width, height)) = client_size() else {
        return forward;
    };
    let Some(mut state) = STATE.get().and_then(Mutex::try_lock) else {
        return forward;
    };
    state.menu.set_viewport(width, height);
    let captured = state.menu.captures(x, y);

    match message {
        WM_MOUSEMOVE => {
            state.menu.pointer_moved(x, y);
            if !MOVING.load(Relaxed) && state.menu.tick(0.0) {
                request_frame();
            }
            // A drag that began in Discord (left button still held) goes on.
            let dragging_discord = wparam.0 & 1 != 0 && !state.pressed;
            if captured && !dragging_discord {
                // Tell Discord the pointer left, so nothing below stays hovered.
                return Handled::Forward(LPARAM(-1));
            }
        }
        // The button sits on the draggable title bar; claim it as client area.
        // Nothing else, so the window can still be resized by its edges.
        WM_NCHITTEST if state.menu.on_button(x, y) => return Handled::Consumed(HTCLIENT as isize),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let action = state.menu.click(x, y);
            if state.menu.take_chime() {
                audio::play();
            }
            if let Some(action) = action {
                (state.on_action)(&action);
            }
            request_frame();
            state.pressed = captured;
            if captured {
                return Handled::Consumed(0);
            }
        }
        // Only the release of a press the menu took is its own.
        WM_LBUTTONUP if state.pressed => {
            state.pressed = false;
            return Handled::Consumed(0);
        }
        WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL
            if captured =>
        {
            return Handled::Consumed(0)
        }
        _ => {}
    }
    forward
}

/// The largest visible top-level window of this process.
fn main_window() -> Option<HWND> {
    unsafe extern "system" fn visit(window: HWND, best: LPARAM) -> BOOL {
        let mut owner = 0;
        let mut rect = RECT::default();
        // SAFETY: `best` is the pointer passed to `EnumWindows` below, and the
        // other arguments are valid output locations.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut owner));
            if owner == GetCurrentProcessId()
                && IsWindowVisible(window).as_bool()
                && GetClientRect(window, &mut rect).is_ok()
            {
                let best = &mut *(best.0 as *mut (i64, usize));
                let area = i64::from(rect.right) * i64::from(rect.bottom);
                if area > best.0 {
                    *best = (area, window.0 as usize);
                }
            }
        }
        TRUE
    }

    let mut best = (0i64, 0usize);
    // SAFETY: `visit` only uses the pointer during this call.
    unsafe { EnumWindows(Some(visit), LPARAM(&mut best as *mut _ as isize)) }.ok()?;
    (best.1 != 0).then_some(HWND(best.1 as *mut _))
}

/// Whether this process shows its main window yet, not just the small one
/// Discord displays while starting.
pub fn has_window() -> bool {
    main_window().is_some_and(|window| {
        let mut rect = RECT::default();
        // SAFETY: `rect` is a valid output location.
        let shown = unsafe { GetClientRect(window, &mut rect) }.is_ok();
        shown && rect.right >= MIN_WIDTH && rect.bottom >= MIN_HEIGHT
    })
}
