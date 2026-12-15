//! Native Win32 creation and desktop-root bottom-pinning helpers for [`crate::desktop_window`].

use deskr_platform::{PlatformError, SurfacePresentationMode};
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetWindowPos, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::PCWSTR;

use crate::desktop_window_state::{DesktopWindowConfig, WindowState};

pub(crate) fn create_layer_hwnd(
    desktop_root_hwnd: isize,
    hinstance: HINSTANCE,
    class_name: PCWSTR,
    cfg: &DesktopWindowConfig,
) -> Result<HWND, PlatformError> {
    let title_w: Vec<u16> = cfg.title.encode_utf16().chain(std::iter::once(0)).collect();
    let owner = HWND(desktop_root_hwnd as *mut std::ffi::c_void);
    let mode_flag = match cfg.presentation {
        SurfacePresentationMode::LayeredBitmap => WS_EX_LAYERED,
        SurfacePresentationMode::DirectComposition => WS_EX_NOREDIRECTIONBITMAP,
    };
    // SAFETY: `class_name` is registered with `hinstance`; `lpCreateParams` is attached later.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | mode_flag,
            class_name,
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            cfg.x,
            cfg.y,
            cfg.width,
            cfg.height,
            Some(owner),
            None,
            Some(hinstance),
            None,
        )
    };
    match hwnd {
        Ok(h) if !h.0.is_null() => Ok(h),
        Ok(_) | Err(_) => Err(PlatformError::OperationFailed(
            "CreateWindowExW for DesktopLayerWindow failed".into(),
        )),
    }
}

pub(crate) fn pin_above_desktop_root(hwnd: HWND, state: &WindowState) -> Result<(), PlatformError> {
    pin_above_desktop_root_with_visibility(hwnd, state, true)
}

pub(crate) fn pin_above_desktop_root_with_visibility(
    hwnd: HWND,
    state: &WindowState,
    initially_visible: bool,
) -> Result<(), PlatformError> {
    let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    if initially_visible {
        flags |= SWP_SHOWWINDOW;
    } else {
        state.last_visible.set(Some(false));
    }
    state.pinning_bottom.set(true);
    // SAFETY: `HWND_BOTTOM` pins the owned window immediately above its `desktop_root_hwnd` owner.
    let res = unsafe { SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, flags) };
    state.pinning_bottom.set(false);
    res.map_err(|e| {
        PlatformError::OperationFailed(format!("SetWindowPos(HWND_BOTTOM) failed: {e}"))
    })
}
