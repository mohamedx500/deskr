//! Desktop-layer `WS_POPUP` window owned by `desktop_root_hwnd` (`GWLP_HWNDPARENT`).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_HWNDPARENT,
    GWLP_USERDATA, GetWindowLongPtrW, HWND_BOTTOM, IsWindow, IsWindowVisible, MSG, PM_REMOVE,
    PeekMessageW, RegisterWindowMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SendMessageW, SetWindowLongPtrW, SetWindowPos, TranslateMessage, WINDOWPOS,
    WM_CLOSE, WM_DPICHANGED, WM_NCDESTROY, WM_WINDOWPOSCHANGING, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::desktop_surface::{
    ZOrderPlacement, has_desktop_layer_ex_styles, inspect_z_order, is_window_cloaked,
    paint_layered_argb_surface, window_rect,
};
use crate::win32_raii::{OwnedHwnd, RegisteredClass};

static CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Configuration for creating a desktop-layer S1 surface window.
#[derive(Debug, Clone)]
pub struct DesktopWindowConfig {
    /// Window title (for diagnostics only; `WS_POPUP` has no titlebar).
    pub title: String,
    /// Initial X coordinate in screen pixels.
    pub x: i32,
    /// Initial Y coordinate in screen pixels.
    pub y: i32,
    /// Initial width in pixels.
    pub width: i32,
    /// Initial height in pixels.
    pub height: i32,
}

impl Default for DesktopWindowConfig {
    fn default() -> Self {
        Self {
            title: "deskr_s1_box".into(),
            x: 120,
            y: 120,
            width: 320,
            height: 220,
        }
    }
}

struct WindowState {
    taskbar_created_msg: u32,
    dpi_changed_count: Cell<u32>,
    last_dpi: Cell<u32>,
    taskbar_created_count: Cell<u32>,
    close_requested: Cell<bool>,
}

impl WindowState {
    const fn new(taskbar_created_msg: u32) -> Self {
        Self {
            taskbar_created_msg,
            dpi_changed_count: Cell::new(0),
            last_dpi: Cell::new(96),
            taskbar_created_count: Cell::new(0),
            close_requested: Cell::new(false),
        }
    }
}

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
    /// Creates, renders (`UpdateLayeredWindow`), and pins a desktop-layer window to `HWND_BOTTOM`.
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
        let state = Rc::new(WindowState::new(taskbar_created_msg));
        let handle = OwnedHwnd::attach_state(hwnd, class, &state);
        paint_layered_argb_surface(handle.hwnd(), cfg.x, cfg.y, cfg.width, cfg.height)?;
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

    /// Checks `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED` and absence of `WS_EX_APPWINDOW`.
    #[must_use]
    pub fn is_excluded_from_taskbar_and_alttab(&self) -> bool {
        has_desktop_layer_ex_styles(self.handle.hwnd())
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

/// Drains currently queued Win32 messages on the calling thread.
pub fn pump_pending_messages() {
    let mut msg = MSG::default();
    // SAFETY: `PeekMessageW` / `TranslateMessage` / `DispatchMessageW` operate on `msg`.
    while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
        // SAFETY: Standard Win32 message dispatch for `msg`.
        unsafe {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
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
    // SAFETY: `class_name` is registered with `hinstance`; `lpCreateParams` is attached later.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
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
        WM_WINDOWPOSCHANGING => {
            // SAFETY: `lparam` points to mutable `WINDOWPOS` during `WM_WINDOWPOSCHANGING`.
            let wp = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            if (wp.flags & SWP_NOZORDER).0 == 0 {
                wp.hwndInsertAfter = HWND_BOTTOM;
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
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
        WM_CLOSE => {
            state.close_requested.set(true);
            // SAFETY: Destroys only this window (`WM_NCDESTROY` reclaims its `Rc`).
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        _ => {
            // SAFETY: Default window message handling.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
