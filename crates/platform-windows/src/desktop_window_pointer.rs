//! Pointer tracking (`TME_LEAVE`), keyboard/focus, animated hit height, and menu forwarding for `DesktopLayerWindow`.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, mpsc};

use deskr_core::{BoxId, RectI32};
use deskr_platform::{HostInputEvent, KeyModifiers, MouseButton, VirtualKey};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F2, VK_F5, VK_HOME, VK_LEFT,
    VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, HTTRANSPARENT, MA_ACTIVATE, MA_NOACTIVATE, WM_CAPTURECHANGED, WM_CHAR,
    WM_CONTEXTMENU, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use crate::context_menu::try_forward_context_menu_msg;

/// Win32 `WM_MOUSELEAVE` (`0x02A3`) delivered after `TrackMouseEvent(TME_LEAVE)`.
const WM_MOUSELEAVE: u32 = 0x02A3;

/// Pointer, keyboard, focus, and animated clipping state attached to a `DesktopLayerWindow`.
#[derive(Default)]
pub(crate) struct WindowInputState {
    pub(crate) box_id: Cell<Option<BoxId>>,
    pub(crate) is_unboxed_overlay: Cell<bool>,
    pub(crate) input_tx: RefCell<Option<mpsc::Sender<HostInputEvent>>>,
    pub(crate) wakeup: RefCell<Option<Arc<dyn Fn() + Send + Sync>>>,
    pub(crate) mouse_tracked: Cell<bool>,
    pub(crate) left_captured: Cell<bool>,
    pub(crate) animated_hit_height_px: Cell<Option<i32>>,
    pub(crate) interactive_focus_rects_px: RefCell<Vec<RectI32>>,
    pub(crate) last_dpi: Cell<u32>,
}

impl WindowInputState {
    pub(crate) fn new() -> Self {
        let st = Self::default();
        st.last_dpi.set(96);
        st
    }

    pub(crate) fn emit(&self, ev: HostInputEvent) {
        if let Some(tx) = self.input_tx.borrow().as_ref()
            && tx.send(ev).is_ok()
            && let Some(wake) = self.wakeup.borrow().as_ref()
        {
            wake();
        }
    }
}

pub(crate) fn cursor_distance_outside_bounds(bounds: (i32, i32, i32, i32)) -> Option<i32> {
    let mut pt = POINT::default();
    // SAFETY: Queries physical screen cursor position for hover/auto-rollup reconciliation.
    unsafe { GetCursorPos(&raw mut pt) }.ok()?;
    let dx = (bounds.0 - pt.x).max(pt.x - (bounds.2 - 1)).max(0);
    let dy = (bounds.1 - pt.y).max(pt.y - (bounds.3 - 1)).max(0);
    Some(dx.max(dy))
}

pub(crate) fn nchittest_animated_height(ly: i32, state: &WindowInputState) -> Option<LRESULT> {
    if let Some(h) = state.animated_hit_height_px.get()
        && ly >= h.max(0)
    {
        return Some(LRESULT(HTTRANSPARENT as isize));
    }
    None
}

pub(crate) fn handle_pointer_and_key_msg(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    input: &WindowInputState,
) -> Option<LRESULT> {
    if let Some(res) = try_forward_context_menu_msg(msg, wparam, lparam) {
        return Some(res);
    }
    if msg == WM_MOUSEACTIVATE {
        return Some(handle_mouse_activate(hwnd, input));
    }
    let Some(box_id) = input.box_id.get() else {
        return input.is_unboxed_overlay.get().then(|| handle_overlay_msg(hwnd, msg, wparam, lparam, input)).flatten();
    };
    match msg {
        WM_MOUSEMOVE => {
            ensure_track_mouse_leave(hwnd, input);
            let (x_dip, y_dip) = lparam_to_dip(lparam, input.last_dpi.get());
            input.emit(HostInputEvent::PointerMovedBox {
                box_id, x_dip, y_dip, screen_px: client_to_screen_px(hwnd, lparam), modifiers: sample_modifiers(),
            });
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            input.mouse_tracked.set(false);
            input.emit(HostInputEvent::PointerLeftBox { box_id });
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            handle_mouse_down(hwnd, msg, lparam, box_id, input);
            Some(LRESULT(0))
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            handle_mouse_up(hwnd, msg, lparam, box_id, input);
            (msg == WM_LBUTTONUP).then_some(LRESULT(0))
        }
        WM_LBUTTONDBLCLK => {
            let (x_dip, y_dip) = lparam_to_dip(lparam, input.last_dpi.get());
            input.emit(HostInputEvent::DoubleClickBox { box_id, x_dip, y_dip });
            Some(LRESULT(0))
        }
        WM_CONTEXTMENU => {
            emit_context_menu_msg(hwnd, lparam, box_id, input);
            Some(LRESULT(0))
        }
        _ => handle_key_and_wheel_msg(hwnd, msg, wparam, lparam, box_id, input),
    }
}

fn emit_context_menu_msg(hwnd: HWND, lparam: LPARAM, box_id: BoxId, input: &WindowInputState) {
    let mut pt = POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    };
    if pt.x == -1 && pt.y == -1 {
        // SAFETY: Queries cursor position when `WM_CONTEXTMENU` was invoked via keyboard.
        let _ = unsafe { GetCursorPos(&raw mut pt) };
    }
    let mut client = pt;
    // SAFETY: Converts screen point `client` to window client coordinates.
    let _ = unsafe { ScreenToClient(hwnd, &raw mut client) };
    let scale = 96.0 / input.last_dpi.get().max(96) as f32;
    input.emit(HostInputEvent::ContextMenuBox {
        box_id, x_dip: client.x as f32 * scale, y_dip: client.y as f32 * scale,
        screen_x: pt.x, screen_y: pt.y,
    });
}

fn handle_key_and_wheel_msg(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    box_id: BoxId,
    input: &WindowInputState,
) -> Option<LRESULT> {
    match msg {
        WM_CAPTURECHANGED => {
            if lparam.0 != hwnd.0 as isize && input.left_captured.replace(false) {
                input.emit(HostInputEvent::MouseUpBox {
                    box_id,
                    button: MouseButton::Left,
                    x_dip: 0.0,
                    y_dip: 0.0,
                    screen_px: None,
                    modifiers: sample_modifiers(),
                });
            }
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as f32 / 120.0 * 36.0;
            input.emit(HostInputEvent::WheelBox { box_id, delta_y: delta });
            Some(LRESULT(0))
        }
        WM_KEYDOWN => {
            let modifiers = sample_modifiers();
            let key = map_virtual_key(wparam.0 as u16, modifiers);
            input.emit(HostInputEvent::KeyDownBox { box_id, key, modifiers });
            Some(LRESULT(0))
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32)
                && !ch.is_control()
            {
                input.emit(HostInputEvent::CharBox { box_id, ch });
            }
            Some(LRESULT(0))
        }
        WM_KILLFOCUS => {
            input.emit(HostInputEvent::FocusLostBox { box_id });
            Some(LRESULT(0))
        }
        _ => None,
    }
}

fn handle_mouse_activate(hwnd: HWND, input: &WindowInputState) -> LRESULT {
    let rects = input.interactive_focus_rects_px.borrow();
    if rects.is_empty() {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    let mut pt = POINT::default();
    // SAFETY: Queries cursor position to decide selective click-to-focus.
    if unsafe { GetCursorPos(&raw mut pt) }.is_err() {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    // SAFETY: Maps screen cursor `pt` to client coordinates on `hwnd`.
    if !unsafe { ScreenToClient(hwnd, &raw mut pt) }.as_bool() {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    let inside_interactive = rects
        .iter()
        .any(|r| pt.x >= r.x && pt.y >= r.y && pt.x < r.x + r.width && pt.y < r.y + r.height);
    if inside_interactive {
        LRESULT(MA_ACTIVATE as isize)
    } else {
        LRESULT(MA_NOACTIVATE as isize)
    }
}

fn handle_mouse_down(
    hwnd: HWND,
    msg: u32,
    lparam: LPARAM,
    box_id: BoxId,
    input: &WindowInputState,
) {
    let (x_dip, y_dip) = lparam_to_dip(lparam, input.last_dpi.get());
    let button = match msg {
        WM_LBUTTONDOWN => {
            // SAFETY: Captures pointer drag within `hwnd` and sets focus when interactive.
            unsafe {
                let _ = SetCapture(hwnd);
                input.left_captured.set(true);
                if handle_mouse_activate(hwnd, input).0 == MA_ACTIVATE as isize {
                    let _ = SetFocus(Some(hwnd));
                }
            }
            MouseButton::Left
        }
        WM_RBUTTONDOWN => MouseButton::Right,
        _ => MouseButton::Middle,
    };
    input.emit(HostInputEvent::MouseDownBox {
        box_id,
        button,
        x_dip,
        y_dip,
        screen_px: client_to_screen_px(hwnd, lparam),
        modifiers: sample_modifiers(),
    });
}

fn handle_mouse_up(hwnd: HWND, msg: u32, lparam: LPARAM, box_id: BoxId, input: &WindowInputState) {
    let (x_dip, y_dip) = lparam_to_dip(lparam, input.last_dpi.get());
    let button = if msg == WM_LBUTTONUP {
        input.left_captured.set(false);
        // SAFETY: Releases capture paired with `WM_LBUTTONDOWN`.
        let _ = unsafe { ReleaseCapture() };
        MouseButton::Left
    } else {
        MouseButton::Right
    };
    input.emit(HostInputEvent::MouseUpBox {
        box_id, button, x_dip, y_dip,
        screen_px: client_to_screen_px(hwnd, lparam), modifiers: sample_modifiers(),
    });
    if msg == WM_LBUTTONUP
        && crate::desktop_surface::window_rect(hwnd)
            .is_ok_and(|b| cursor_distance_outside_bounds(b) != Some(0))
    {
        input.mouse_tracked.set(false);
        input.emit(HostInputEvent::PointerLeftBox { box_id });
    }
}

fn handle_overlay_msg(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, input: &WindowInputState) -> Option<LRESULT> {
    let (x_dip, y_dip) = lparam_to_dip(lparam, input.last_dpi.get());
    let screen_px = || client_to_screen_px(hwnd, lparam);
    match msg {
        WM_MOUSEMOVE => {
            ensure_track_mouse_leave(hwnd, input);
            input.emit(HostInputEvent::OverlayPointerMoved { x_dip, y_dip, screen_px: screen_px() });
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            input.mouse_tracked.set(false);
            input.emit(HostInputEvent::OverlayPointerLeft);
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => handle_overlay_button_down(hwnd, msg, x_dip, y_dip, screen_px(), input),
        WM_LBUTTONUP | WM_RBUTTONUP => handle_overlay_button_up(msg, x_dip, y_dip, screen_px(), input),
        WM_CAPTURECHANGED => {
            if lparam.0 != hwnd.0 as isize && input.left_captured.replace(false) {
                input.emit(HostInputEvent::OverlayMouseUp { button: MouseButton::Left, x_dip: 0.0, y_dip: 0.0, screen_px: None });
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONDBLCLK => {
            input.emit(HostInputEvent::OverlayDoubleClick { x_dip, y_dip });
            Some(LRESULT(0))
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_F5.0 => {
            input.emit(HostInputEvent::DesktopRefreshRequested);
            Some(LRESULT(0))
        }
        WM_CONTEXTMENU => {
            let pt = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
            let mut client = pt;
            // SAFETY: Converts screen point to overlay client pixels.
            let _ = unsafe { ScreenToClient(hwnd, &raw mut client) };
            let scale = 96.0 / input.last_dpi.get().max(96) as f32;
            input.emit(HostInputEvent::OverlayContextMenu { x_dip: client.x as f32 * scale, y_dip: client.y as f32 * scale, screen_x: pt.x, screen_y: pt.y });
            Some(LRESULT(0))
        }
        _ => None,
    }
}

fn handle_overlay_button_down(hwnd: HWND, msg: u32, x_dip: f32, y_dip: f32, screen_px: Option<(i32, i32)>, input: &WindowInputState) -> Option<LRESULT> {
    let button = if msg == WM_LBUTTONDOWN {
        // SAFETY: Captures pointer drag across empty desktop and Boxes on `hwnd`.
        unsafe { let _ = SetCapture(hwnd); }
        input.left_captured.set(true);
        MouseButton::Left
    } else {
        MouseButton::Right
    };
    input.emit(HostInputEvent::OverlayMouseDown { button, x_dip, y_dip, screen_px, modifiers: sample_modifiers() });
    Some(LRESULT(0))
}

fn handle_overlay_button_up(msg: u32, x_dip: f32, y_dip: f32, screen_px: Option<(i32, i32)>, input: &WindowInputState) -> Option<LRESULT> {
    let button = if msg == WM_LBUTTONUP {
        input.left_captured.set(false);
        // SAFETY: Releases mouse capture paired with `WM_LBUTTONDOWN`.
        let _ = unsafe { ReleaseCapture() };
        MouseButton::Left
    } else {
        MouseButton::Right
    };
    input.emit(HostInputEvent::OverlayMouseUp { button, x_dip, y_dip, screen_px });
    (msg == WM_LBUTTONUP).then_some(LRESULT(0))
}

fn client_to_screen_px(hwnd: HWND, lparam: LPARAM) -> Option<(i32, i32)> {
    let mut pt = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
    // SAFETY: Converts `WM_*` client coordinates into stable virtual-screen physical pixels.
    unsafe { ClientToScreen(hwnd, &raw mut pt) }.as_bool().then_some((pt.x, pt.y))
}

fn ensure_track_mouse_leave(hwnd: HWND, input: &WindowInputState) {
    if input.mouse_tracked.replace(true) {
        return;
    }
    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
    // SAFETY: Arms one-shot `WM_MOUSELEAVE` delivery without polling.
    if unsafe { TrackMouseEvent(&raw mut tme) }.is_err() {
        input.mouse_tracked.set(false);
    } else if let Some(box_id) = input.box_id.get() {
        input.emit(HostInputEvent::PointerEnteredBox { box_id });
    }
}

fn lparam_to_dip(lparam: LPARAM, dpi: u32) -> (f32, f32) {
    let scale = 96.0 / dpi.max(96) as f32;
    ((lparam.0 & 0xFFFF) as i16 as f32 * scale, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 * scale)
}

fn sample_modifiers() -> KeyModifiers {
    // SAFETY: `GetKeyState` reads synchronous thread input modifier state.
    unsafe {
        KeyModifiers {
            ctrl: (GetKeyState(i32::from(VK_CONTROL.0)) & -0x8000i16) != 0,
            shift: (GetKeyState(i32::from(VK_SHIFT.0)) & -0x8000i16) != 0,
            alt: (GetKeyState(i32::from(VK_MENU.0)) & -0x8000i16) != 0,
        }
    }
}

fn map_virtual_key(vk: u16, _modifiers: KeyModifiers) -> VirtualKey {
    match vk {
        x if x == VK_LEFT.0 => VirtualKey::Left,
        x if x == VK_RIGHT.0 => VirtualKey::Right,
        x if x == VK_UP.0 => VirtualKey::Up,
        x if x == VK_DOWN.0 => VirtualKey::Down,
        x if x == VK_HOME.0 => VirtualKey::Home,
        x if x == VK_END.0 => VirtualKey::End,
        x if x == VK_PRIOR.0 => VirtualKey::PageUp,
        x if x == VK_NEXT.0 => VirtualKey::PageDown,
        x if x == VK_RETURN.0 => VirtualKey::Enter,
        x if x == VK_ESCAPE.0 => VirtualKey::Escape,
        x if x == VK_F2.0 => VirtualKey::F2,
        x if x == VK_DELETE.0 => VirtualKey::Delete,
        x if x == VK_TAB.0 => VirtualKey::Tab,
        x if x == VK_BACK.0 => VirtualKey::Backspace,
        other => VirtualKey::Other(other),
    }
}
