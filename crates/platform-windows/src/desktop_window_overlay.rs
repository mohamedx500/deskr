//! Unboxed desktop overlay pointer, keyboard, and context-menu message handlers.

use deskr_platform::{HostInputEvent, MouseButton};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_F5};
use windows::Win32::UI::WindowsAndMessaging::{
    WM_CAPTURECHANGED, WM_CONTEXTMENU, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use crate::desktop_window_pointer::{
    WM_MOUSELEAVE, WindowInputState, client_to_screen_px, ensure_track_mouse_leave, lparam_to_dip,
    sample_modifiers,
};

pub(crate) fn handle_overlay_msg(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    input: &WindowInputState,
) -> Option<LRESULT> {
    let (x_dip, y_dip) = lparam_to_dip(lparam, input.last_dpi.get());
    let screen_px = || client_to_screen_px(hwnd, lparam);
    match msg {
        WM_MOUSEMOVE => {
            ensure_track_mouse_leave(hwnd, input);
            input.emit(HostInputEvent::OverlayPointerMoved {
                x_dip,
                y_dip,
                screen_px: screen_px(),
            });
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            input.mouse_tracked.set(false);
            input.emit(HostInputEvent::OverlayPointerLeft);
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            handle_overlay_button_down(hwnd, msg, x_dip, y_dip, screen_px(), input)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            handle_overlay_button_up(msg, x_dip, y_dip, screen_px(), input)
        }
        WM_CAPTURECHANGED => {
            if lparam.0 != hwnd.0 as isize && input.left_captured.replace(false) {
                input.emit(HostInputEvent::OverlayMouseUp {
                    button: MouseButton::Left,
                    x_dip: 0.0,
                    y_dip: 0.0,
                    screen_px: None,
                });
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
            emit_overlay_context_menu(hwnd, lparam, input);
            Some(LRESULT(0))
        }
        _ => None,
    }
}

fn emit_overlay_context_menu(hwnd: HWND, lparam: LPARAM, input: &WindowInputState) {
    let pt = POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    };
    let mut client = pt;
    // SAFETY: Converts screen point to overlay client pixels.
    let _ = unsafe { ScreenToClient(hwnd, &raw mut client) };
    let scale = 96.0 / input.last_dpi.get().max(96) as f32;
    input.emit(HostInputEvent::OverlayContextMenu {
        x_dip: client.x as f32 * scale,
        y_dip: client.y as f32 * scale,
        screen_x: pt.x,
        screen_y: pt.y,
    });
}

fn handle_overlay_button_down(
    hwnd: HWND,
    msg: u32,
    x_dip: f32,
    y_dip: f32,
    screen_px: Option<(i32, i32)>,
    input: &WindowInputState,
) -> Option<LRESULT> {
    let button = if msg == WM_LBUTTONDOWN {
        // SAFETY: Captures pointer drag across empty desktop and Boxes on `hwnd`.
        unsafe {
            let _ = SetCapture(hwnd);
        }
        input.left_captured.set(true);
        MouseButton::Left
    } else {
        MouseButton::Right
    };
    input.emit(HostInputEvent::OverlayMouseDown {
        button,
        x_dip,
        y_dip,
        screen_px,
        modifiers: sample_modifiers(),
    });
    Some(LRESULT(0))
}

fn handle_overlay_button_up(
    msg: u32,
    x_dip: f32,
    y_dip: f32,
    screen_px: Option<(i32, i32)>,
    input: &WindowInputState,
) -> Option<LRESULT> {
    let button = if msg == WM_LBUTTONUP {
        input.left_captured.set(false);
        // SAFETY: Releases mouse capture paired with `WM_LBUTTONDOWN`.
        let _ = unsafe { ReleaseCapture() };
        MouseButton::Left
    } else {
        MouseButton::Right
    };
    input.emit(HostInputEvent::OverlayMouseUp {
        button,
        x_dip,
        y_dip,
        screen_px,
    });
    (msg == WM_LBUTTONUP).then_some(LRESULT(0))
}
