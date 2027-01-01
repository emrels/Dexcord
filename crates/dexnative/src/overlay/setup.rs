//! Putting the detours and the window procedure into Discord.

use super::input::window_proc;
use super::window::main_window;
use super::{
    on_draw_roots, on_insert, on_push, on_window_draw, request_frame, slot_layout, styles, DrawFn,
    InsertFn, PushFn, State, DETOURS, DRAW_ROOTS, ENABLE, FORCE_FRAME, INSERT, INVALIDATOR,
    ORIGINAL_PROC, PUSH, SET_DIRTY, STATE, WINDOW, WINDOW_DRAW,
};
use crate::builds::Build;
use crate::ui::menu::{Menu, MenuAction};
use crate::ui::panels::Panels;
use crate::ui::popup::Popups;
use crate::ui::slots::Slots;
use crate::ui::text::TextPainter;
use crate::ui::wave::player;
use dexcore::scene::SlotPlace;
use dexcore::{DexError, DexResult};
use parking_lot::Mutex;
use retour::RawDetour;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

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

    player::prepare();
    STATE
        .set(Mutex::new(State {
            menu,
            panels: Panels::default(),
            slots: Slots::default(),
            composer: Slots::new(SlotPlace::Composer),
            popups: Popups::default(),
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
