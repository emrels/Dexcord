//! Questions about Discord's window.

use super::WINDOW;
use std::sync::atomic::Ordering::Relaxed;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, TRUE};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetWindowThreadProcessId, IsWindowVisible,
};

/// Smallest client area taken to be Discord's main window.
const MIN_WIDTH: i32 = 800;
const MIN_HEIGHT: i32 = 450;

pub(super) fn client_size() -> Option<(f32, f32)> {
    let window = HWND(WINDOW.load(Relaxed) as *mut _);
    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid output location.
    unsafe { GetClientRect(window, &mut rect) }.ok()?;
    Some((rect.right as f32, rect.bottom as f32))
}

/// Device pixels per logical pixel on the monitor the window is on.
pub(super) fn scale() -> f32 {
    let window = HWND(WINDOW.load(Relaxed) as *mut _);
    // SAFETY: asking about a window of this process; zero means it is gone.
    let dpi = unsafe { GetDpiForWindow(window) };
    if dpi == 0 {
        return 1.0;
    }
    dpi as f32 / 96.0
}

/// The largest visible top-level window of this process.
pub(super) fn main_window() -> Option<HWND> {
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
