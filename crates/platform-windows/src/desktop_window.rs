//! Desktop-layer `WS_POPUP` window owned by `desktop_root_hwnd` (`GWLP_HWNDPARENT`).

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use deskr_platform::{PlatformError, SurfacePresentationMode};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_HWNDPARENT, GWLP_USERDATA,
    GetWindowLongPtrW, HTCLIENT, HTTRANSPARENT, HWND_BOTTOM, IsWindow, IsWindowVisible,
    RegisterWindowMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SendMessageW, SetWindowLongPtrW, SetWindowPos, WINDOWPOS, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_WINDOWPOSCHANGING, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::desktop_surface::{
    ZOrderPlacement, has_desktop_layer_ex_styles_for, inspect_z_order, is_window_cloaked,
    paint_layered_argb_surface, window_rect,
};
use crate::desktop_window_state::WindowState;
pub use crate::desktop_window_state::{DesktopWindowConfig, pump_pending_messages};
use crate::win32_raii::{OwnedHwnd, RegisteredClass};

static CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Per-pixel-alpha desktop-layer window pinned above `desktop_root_hwnd` and below normal apps.
pub struct DesktopLayerWindow {
    handle: OwnedHwnd,
    state: Rc<WindowState>,
    desktop_root_hwnd: isize,
}

/// Enables `PER_MONITOR_AWARE_V2` DPI awareness for the current process (idempotent).
pub fn enable_per_monitor_dpi_v2() {
    // SAFETY: `SetProcessDpiAwarenessContext` is safe to invoke once before window creation.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

impl DesktopLayerWindow {
    /// Creates and pins a desktop-layer window (`LayeredBitmap` or `DirectComposition`) to `HWND_BOTTOM`.
    pub fn create(
        desktop_root_hwnd: isize,
        cfg: &DesktopWindowConfig,
    ) -> Result<Self, PlatformError> {
        enable_per_monitor_dpi_v2();
        let class_name = format!(
            "DeskrS1Layer_{}_{}",
            std::process::id(),
            CLASS_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class = RegisteredClass::register(&class_name, layer_wndproc)?;
        // SAFETY: `"TaskbarCreated"` is a static null-terminated UTF-16 string.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let hwnd = create_layer_hwnd(
            desktop_root_hwnd,
            class.hinstance(),
            class.class_pcwstr(),
            cfg,
        )?;
        let state = Rc::new(WindowState::new(
            taskbar_created_msg,
            cfg.presentation,
            cfg.corner_radius_px,
        ));
        let handle = OwnedHwnd::attach_state(hwnd, class, &state);
        if cfg.presentation == SurfacePresentationMode::LayeredBitmap {
            paint_layered_argb_surface(handle.hwnd(), cfg.x, cfg.y, cfg.width, cfg.height)?;
        }
        pin_above_desktop_root(handle.hwnd())?;
        Ok(Self {
            handle,
            state,
            desktop_root_hwnd,
        })
    }

    /// Returns the raw `HWND` value as `isize`.
    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.handle.hwnd().0 as isize
    }

    /// Returns the presentation mode configured for this window.
    #[must_use]
    pub fn presentation_mode(&self) -> SurfacePresentationMode {
        self.state.presentation
    }

    /// Returns `true` if the OS reports this window handle as valid and visible.
    #[must_use]
    pub fn is_valid_and_visible(&self) -> bool {
        let hwnd = self.handle.hwnd();
        // SAFETY: `IsWindow` and `IsWindowVisible` safely inspect any `HWND`.
        unsafe { IsWindow(Some(hwnd)).as_bool() && IsWindowVisible(hwnd).as_bool() }
    }

    /// Checks whether DWM currently cloaks this window.
    pub fn is_cloaked(&self) -> Result<bool, PlatformError> {
        is_window_cloaked(self.handle.hwnd())
    }

    /// Checks taskbar/Alt+Tab exclusion and presentation extended styles (`WS_EX_LAYERED` or `WS_EX_NOREDIRECTIONBITMAP`).
    #[must_use]
    pub fn is_excluded_from_taskbar_and_alttab(&self) -> bool {
        has_desktop_layer_ex_styles_for(self.handle.hwnd(), self.state.presentation)
    }

    /// Returns current Z-order placement relative to `progman_hwnd`.
    #[must_use]
    pub fn z_order_placement(&self, progman_hwnd: isize) -> ZOrderPlacement {
        inspect_z_order(self.handle.hwnd(), progman_hwnd)
    }

    /// Returns the DPI reported by `GetDpiForWindow`.
    #[must_use]
    pub fn current_dpi(&self) -> u32 {
        // SAFETY: `GetDpiForWindow` returns DPI for a valid `HWND`.
        unsafe { GetDpiForWindow(self.handle.hwnd()) }
    }

    /// Returns `(left, top, right, bottom)` screen bounds.
    pub fn bounds(&self) -> Result<(i32, i32, i32, i32), PlatformError> {
        window_rect(self.handle.hwnd())
    }

    /// Re-attaches ownership (`GWLP_HWNDPARENT`) and `HWND_BOTTOM` to a new `desktop_root_hwnd`.
    pub fn reattach_to_desktop_root(&mut self, new_root_hwnd: isize) -> Result<(), PlatformError> {
        self.desktop_root_hwnd = new_root_hwnd;
        let hwnd = self.handle.hwnd();
        // SAFETY: Updating `GWLP_HWNDPARENT` on a valid top-level `WS_POPUP` sets its owner.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, new_root_hwnd) };
        pin_above_desktop_root(hwnd)
    }

    /// Posts `WM_DPICHANGED` with `(dpi, rect)` to verify per-monitor DPI response.
    pub fn dispatch_synthetic_dpi_change(
        &self,
        dpi: u16,
        rect: (i32, i32, i32, i32),
    ) -> Result<(), PlatformError> {
        let mut suggested = RECT {
            left: rect.0,
            top: rect.1,
            right: rect.2,
            bottom: rect.3,
        };
        let wparam = WPARAM(((dpi as usize) << 16) | (dpi as usize));
        let lparam = LPARAM((&raw mut suggested) as isize);
        // SAFETY: `suggested` stays valid for the synchronous `SendMessageW(WM_DPICHANGED)` call.
        unsafe {
            SendMessageW(
                self.handle.hwnd(),
                WM_DPICHANGED,
                Some(wparam),
                Some(lparam),
            )
        };
        Ok(())
    }

    /// Sends `WM_CLOSE` to close only this desktop-layer window cleanly.
    pub fn request_close(&self) {
        // SAFETY: `SendMessageW(WM_CLOSE)` on own `HWND` synchronously notifies `wndproc`.
        unsafe { SendMessageW(self.handle.hwnd(), WM_CLOSE, None, None) };
    }

    /// Pumps pending Win32 messages for up to `duration`.
    pub fn pump_messages_for(&self, duration: Duration) {
        let start = Instant::now();
        while start.elapsed() < duration {
            pump_pending_messages();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Returns `(dpi_changed_count, last_dpi, taskbar_created_count, close_requested)`.
    #[must_use]
    pub fn state_snapshot(&self) -> (u32, u32, u32, bool) {
        (
            self.state.dpi_changed_count.get(),
            self.state.last_dpi.get(),
            self.state.taskbar_created_count.get(),
            self.state.close_requested.get(),
        )
    }
}

fn create_layer_hwnd(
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

fn pin_above_desktop_root(hwnd: HWND) -> Result<(), PlatformError> {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    // SAFETY: `HWND_BOTTOM` pins the owned window immediately above its `desktop_root_hwnd` owner.
    unsafe { SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, flags) }.map_err(|e| {
        PlatformError::OperationFailed(format!("SetWindowPos(HWND_BOTTOM) failed: {e}"))
    })
}

// SAFETY: Standard Win32 window procedure invoked by `DispatchMessageW` / `SendMessageW`.
unsafe extern "system" fn layer_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        // SAFETY: Clears `GWLP_USERDATA` and reclaims the window's `Rc<WindowState>` once.
        let ptr = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *const WindowState;
        if !ptr.is_null() {
            // SAFETY: `ptr` was stored via `Rc::into_raw` when `hwnd` was attached.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: Forward `WM_NCDESTROY` to default window procedure.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `GWLP_USERDATA` holds either null or a live `Rc<WindowState>` pointer.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowState;
    // SAFETY: Shared `&WindowState` permits safe re-entrant `wndproc` dispatch (`SetWindowPos`).
    if let Some(state) = unsafe { ptr.as_ref() } {
        return handle_state_msg(hwnd, msg, wparam, lparam, state);
    }
    // SAFETY: Fallback to default Win32 window handling.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn handle_state_msg(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    state: &WindowState,
) -> LRESULT {
    if msg == state.taskbar_created_msg && state.taskbar_created_msg != 0 {
        state
            .taskbar_created_count
            .set(state.taskbar_created_count.get().saturating_add(1));
        return LRESULT(0);
    }
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT if state.presentation == SurfacePresentationMode::DirectComposition => {
            // SAFETY: Validates the update region so DWM/Win32 does not spin `WM_PAINT`.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            LRESULT(0)
        }
        WM_NCHITTEST
            if state.presentation == SurfacePresentationMode::DirectComposition
                && state.corner_radius_px > 0 =>
        {
            handle_rounded_nchittest(hwnd, lparam, state.corner_radius_px)
        }
        WM_WINDOWPOSCHANGING => {
            // SAFETY: `lparam` points to mutable `WINDOWPOS` during `WM_WINDOWPOSCHANGING`.
            let wp = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            if (wp.flags & SWP_NOZORDER).0 == 0 {
                wp.hwndInsertAfter = HWND_BOTTOM;
            }
            LRESULT(0)
        }
        WM_DPICHANGED => handle_dpi_changed(hwnd, wparam, lparam, state),
        WM_CLOSE => {
            state.close_requested.set(true);
            // SAFETY: Destroys only this window (`WM_DESTROY` revokes OLE drop target, `WM_NCDESTROY` reclaims `Rc`).
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            if state.drag_drop_registered.replace(false) {
                crate::ole_drop_target::revoke_drag_drop_raw(hwnd);
            }
            // SAFETY: Forward `WM_DESTROY` to default window procedure.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => {
            // SAFETY: Default window message handling.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM, state: &WindowState) -> LRESULT {
    let dpi = u32::try_from((wparam.0 >> 16) & 0xFFFF).unwrap_or(96);
    state
        .dpi_changed_count
        .set(state.dpi_changed_count.get().saturating_add(1));
    state.last_dpi.set(dpi);
    // SAFETY: `lparam` points to the suggested `RECT` for `WM_DPICHANGED`.
    let rect = unsafe { &*(lparam.0 as *const RECT) };
    // SAFETY: Applies the OS-suggested DPI rect while keeping Z-order pinned.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            None,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
    LRESULT(0)
}

fn handle_rounded_nchittest(hwnd: HWND, lparam: LPARAM, radius: i32) -> LRESULT {
    let Ok((left, top, right, bottom)) = window_rect(hwnd) else {
        return LRESULT(HTCLIENT as isize);
    };
    let sx = (lparam.0 & 0xFFFF) as i16 as i32;
    let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let lx = sx - left;
    let ly = sy - top;
    let w = right - left;
    let h = bottom - top;
    if point_outside_rounded_corners(lx, ly, w, h, radius) {
        LRESULT(HTTRANSPARENT as isize)
    } else {
        LRESULT(HTCLIENT as isize)
    }
}

fn point_outside_rounded_corners(lx: i32, ly: i32, w: i32, h: i32, r: i32) -> bool {
    if lx < 0 || ly < 0 || lx >= w || ly >= h {
        return true;
    }
    let dx = if lx < r {
        r - lx
    } else if lx >= w - r {
        lx - (w - r - 1)
    } else {
        return false;
    };
    let dy = if ly < r {
        r - ly
    } else if ly >= h - r {
        ly - (h - r - 1)
    } else {
        return false;
    };
    dx * dx + dy * dy > r * r
}
