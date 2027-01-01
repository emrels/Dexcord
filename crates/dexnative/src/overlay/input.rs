//! What the menu takes of the mouse and keyboard, through the window procedure
//! and the message queue.

use super::scenes::{self, press};
use super::window::{client_size, scale};
use super::{request_frame, styles, State, DETOURS, ENABLE, MOVING, ORIGINAL_PROC, STATE, WINDOW};
use crate::ui::wave::player;
use dexcore::scene::UiEvent;
use parking_lot::Mutex;
use std::sync::atomic::Ordering::Relaxed;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Not among the messages `WindowsAndMessaging` names.
const WM_MOUSELEAVE: u32 = 0x02A3;

pub(super) unsafe extern "system" fn window_proc(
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
            // Bit 30: the key was already down.
            let repeated = message.lParam.0 & (1 << 30) != 0;
            let taken = std::panic::catch_unwind(|| {
                take_rescue(kind, key, repeated) || take_key(kind, key)
            });
            if taken.unwrap_or(false) {
                // Nothing is typed either: characters come from the key press.
                message.message = WM_NULL;
            }
        }
    }
    // SAFETY: forwards the hook's own arguments.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// `Ctrl+Alt+Shift+P` turns every plugin's style rules off and on. It needs
/// nothing on screen, which a rule may have taken away.
fn take_rescue(message: u32, key: usize, repeated: bool) -> bool {
    let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
    // SAFETY: reads the calling thread's keyboard state.
    let held = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
    if !down
        || key != usize::from(b'P')
        || ![VK_CONTROL, VK_MENU, VK_SHIFT].iter().all(|k| held(k.0))
    {
        return false;
    }
    if !repeated {
        let off = styles::toggle_suspended();
        tracing::info!(off, "Plugin style rules toggled from the keyboard");
        request_frame();
    }
    true
}

/// Whether the menu keeps this key message from Discord; `Esc` closes it.
fn take_key(message: u32, key: usize) -> bool {
    let Some(mut state) = STATE.get().and_then(Mutex::try_lock) else {
        return false;
    };
    // A plugin's menu only takes the key that closes it.
    if message == WM_KEYDOWN
        && key == usize::from(VK_ESCAPE.0)
        && !state.menu.is_modal()
        && state.popups.is_open()
    {
        if let Some(closed) = state.popups.dismiss() {
            press(closed);
        }
        request_frame();
        return true;
    }
    if !state.menu.takes_key(message, key) {
        return false;
    }
    if message == WM_KEYDOWN && key == usize::from(VK_ESCAPE.0) {
        state.menu.escape();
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

/// Whether the pointer is over something of ours that reacts to a press.
fn over_clickable(window: HWND) -> bool {
    let mut point = POINT::default();
    // SAFETY: `point` is a valid location for both calls.
    let found =
        unsafe { GetCursorPos(&mut point).is_ok() && ScreenToClient(window, &mut point).as_bool() };
    let Some((width, height)) = client_size() else {
        return false;
    };
    let Some(mut state) = STATE.get().and_then(Mutex::try_lock) else {
        return false;
    };
    let scale = scale();
    let (x, y) = (point.x as f32 / scale, point.y as f32 / scale);
    state.menu.set_viewport(width / scale, height / scale);
    scenes::refresh(&mut state);
    state.panels.set_viewport(width / scale, height / scale);
    found
        && (state.menu.clickable(x, y)
            || (!state.menu.is_modal() && plugin_button(&state, x, y).is_some()))
}

/// The plugin button a press at this point lands on: of the open menu, of a
/// panel, or of the title bar while nothing lies over the items there.
fn plugin_button(state: &State, x: f32, y: f32) -> Option<UiEvent> {
    if state.popups.captures(x, y) {
        return state.popups.click(x, y);
    }
    // A press on a panel does not fall through to what it covers.
    if state.panels.captures(x, y) {
        return state.panels.click(x, y);
    }
    (state.slots.click(x, y)).or_else(|| state.composer.click(x, y))
}

/// Let what plugins draw follow the pointer, unless something of Dexcord's
/// covers it.
fn follow_items(state: &mut State, x: f32, y: f32) {
    if state.menu.is_modal() {
        return;
    }
    let panel = state.panels.pointer_moved(x, y);
    let popup = state.popups.pointer_moved(x, y);
    let composer = state.composer.pointer_moved(x, y);
    if state.slots.pointer_moved(x, y) || composer || panel || popup {
        request_frame();
    }
}

/// Tell a plugin what the user pressed.
fn send(state: &mut State, pressed: UiEvent, (x, y): (f32, f32)) {
    state.composer.pressed_at(x, y);
    state.popups.pressed(&pressed);
    press(pressed);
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
            | WM_RBUTTONDBLCLK
            | WM_MBUTTONUP
            | WM_MBUTTONDBLCLK
            | WM_MBUTTONDOWN
            | WM_XBUTTONDOWN
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
            | WM_NCHITTEST
            | WM_NCMOUSEMOVE
    );
    let forward = Handled::Forward(lparam);
    // Dragging the window by its title bar leaves a plugin's menu.
    if message == WM_NCLBUTTONDOWN {
        if let Some(mut state) = STATE.get().and_then(Mutex::try_lock) {
            if let Some(closed) = state.popups.dismiss() {
                press(closed);
                request_frame();
            }
        }
        return forward;
    }
    if message == WM_SETCURSOR {
        // The low word says which part of the window the pointer is over.
        if lparam.0 as u32 & 0xffff == HTCLIENT && over_clickable(window) {
            // SAFETY: a system cursor, which is never destroyed.
            if let Ok(hand) = unsafe { LoadCursorW(None, IDC_HAND) } {
                // SAFETY: as above; this is the window's own thread.
                unsafe { SetCursor(hand) };
                return Handled::Consumed(1);
            }
        }
        return forward;
    }
    // The pointer has left the window: nothing of ours is under it.
    if matches!(message, WM_MOUSELEAVE | WM_NCMOUSELEAVE) {
        if let Some(mut state) = STATE.get().and_then(Mutex::try_lock) {
            follow_items(&mut state, -1.0, -1.0);
        }
        return forward;
    }
    if !pointer {
        return forward;
    }
    let (mut x, mut y) = point_of(lparam);
    let screen = matches!(
        message,
        WM_NCHITTEST | WM_NCMOUSEMOVE | WM_MOUSEWHEEL | WM_MOUSEHWHEEL
    );
    if screen {
        // These carry screen coordinates.
        let mut point = POINT { x, y };
        // SAFETY: `point` is a valid in/out location.
        let _ = unsafe { ScreenToClient(window, &mut point) };
        (x, y) = (point.x, point.y);
    }
    let scale = scale();
    let (x, y) = (x as f32 / scale, y as f32 / scale);
    let Some((width, height)) = client_size() else {
        return forward;
    };
    let Some(mut state) = STATE.get().and_then(Mutex::try_lock) else {
        return forward;
    };
    state.menu.set_viewport(width / scale, height / scale);
    scenes::refresh(&mut state);
    state.panels.set_viewport(width / scale, height / scale);
    if state.swallowed == Some(message) {
        state.swallowed = None;
        return Handled::Consumed(0);
    }
    let left = matches!(message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK);
    let release = match message {
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => Some(WM_RBUTTONUP),
        WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => Some(WM_MBUTTONUP),
        _ => None,
    };
    // A press outside a plugin's menu closes it and goes no further, so that it
    // does nothing unseen in Discord.
    if (left || release.is_some())
        && !state.menu.is_modal()
        && !state.menu.on_button(x, y)
        && state.popups.is_open()
        && !state.popups.captures(x, y)
    {
        let anchor = state.popups.anchor().map(|(p, id)| (p.to_string(), id));
        if let Some(closed) = state.popups.dismiss() {
            press(closed);
        }
        // Another plugin button is pressed all the same; the menu's own only
        // closes it.
        let other = plugin_button(&state, x, y).filter(|pressed| {
            anchor
                != pressed
                    .button
                    .parse()
                    .ok()
                    .map(|id| (pressed.plugin.clone(), id))
        });
        if let Some(pressed) = other.filter(|_| left) {
            send(&mut state, pressed, (x, y));
        }
        state.pressed = left;
        state.swallowed = release;
        request_frame();
        return Handled::Consumed(0);
    }
    // The open menu and a question cover the panels, and a question the
    // title bar's plugin buttons with them.
    let open = state.menu.is_modal() || state.menu.on_button(x, y);
    let pressable = plugin_button(&state, x, y).filter(|_| !open);
    let on_panel = !open
        && (state.popups.captures(x, y) || state.panels.captures(x, y) || pressable.is_some());
    let captured = on_panel || state.menu.captures(x, y);

    match message {
        WM_MOUSEMOVE => {
            state.menu.pointer_moved(x, y);
            follow_items(&mut state, x, y);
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
        // Over the draggable part of the title bar, where plugins' texts lie.
        WM_NCMOUSEMOVE => follow_items(&mut state, x, y),
        // The button sits on the draggable title bar; claim it as client area.
        // Nothing else, so the window can still be resized by its edges.
        WM_NCHITTEST if state.menu.on_button(x, y) || pressable.is_some() => {
            return Handled::Consumed(HTCLIENT as isize)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if let Some(pressed) = pressable {
                send(&mut state, pressed, (x, y));
            }
            let action = state.menu.click(x, y);
            // Dexcord's own menu does not share the screen with a plugin's.
            if state.menu.is_modal() {
                if let Some(closed) = state.popups.dismiss() {
                    press(closed);
                }
            }
            if state.menu.take_chime() {
                player::play();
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
        WM_RBUTTONUP | WM_RBUTTONDBLCLK | WM_MBUTTONUP | WM_MBUTTONDBLCLK if on_panel => {
            return Handled::Consumed(0)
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
