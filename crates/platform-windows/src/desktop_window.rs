//! Desktop-layer `WS_POPUP` window owned by `desktop_root_hwnd` (`GWLP_HWNDPARENT`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWLP_HWNDPARENT, GWLP_USERDATA, GetWindowLongPtrW, HWND_BOTTOM, IsWindow, IsWindowVisible, MSG,
    PM_REMOVE, PeekMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW,
    SetWindowLongPtrW, SetWindowPos, TranslateMessage, UnregisterClassW, WINDOWPOS, WM_CLOSE,
    WM_CREATE, WM_DPICHANGED, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::desktop_surface::{
    ZOrderPlacement, has_desktop_layer_ex_styles, inspect_z_order, is_window_cloaked,
    paint_layered_argb_surface, window_rect,
};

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
    dpi_changed_count: u32,
    last_dpi: u32,
    taskbar_created_count: u32,
    close_requested: bool,
}

/// Per-pixel-alpha desktop-layer window pinned above `desktop_root_hwnd` and below normal apps.
pub struct DesktopLayerWindow {
    hwnd: HWND,
    class_name_w: Vec<u16>,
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
        let class_name_w: Vec<u16> = class_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let hwnd = create_layer_hwnd(desktop_root_hwnd, &class_name_w, cfg)?;
        paint_layered_argb_surface(hwnd, cfg.x, cfg.y, cfg.width, cfg.height)?;
        pin_above_desktop_root(hwnd)?;
        Ok(Self {
            hwnd,
            class_name_w,
            desktop_root_hwnd,
        })
    }

    /// Returns the raw `HWND` value as `isize`.
    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Returns `true` if the OS reports this window handle as valid and visible.
    #[must_use]
    pub fn is_valid_and_visible(&self) -> bool {
        // SAFETY: `IsWindow` and `IsWindowVisible` safely inspect any `HWND`.
        unsafe { IsWindow(Some(self.hwnd)).as_bool() && IsWindowVisible(self.hwnd).as_bool() }
    }

    /// Checks whether DWM currently cloaks this window.
    pub fn is_cloaked(&self) -> Result<bool, PlatformError> {
        is_window_cloaked(self.hwnd)
    }

    /// Checks `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED` and absence of `WS_EX_APPWINDOW`.
    #[must_use]
    pub fn is_excluded_from_taskbar_and_alttab(&self) -> bool {
        has_desktop_layer_ex_styles(self.hwnd)
    }

    /// Returns current Z-order placement relative to `progman_hwnd`.
    #[must_use]
    pub fn z_order_placement(&self, progman_hwnd: isize) -> ZOrderPlacement {
        inspect_z_order(self.hwnd, progman_hwnd)
    }

    /// Returns the DPI reported by `GetDpiForWindow`.
    #[must_use]
    pub fn current_dpi(&self) -> u32 {
        // SAFETY: `GetDpiForWindow` returns DPI for a valid `HWND`.
        unsafe { GetDpiForWindow(self.hwnd) }
    }

    /// Returns `(left, top, right, bottom)` screen bounds.
    pub fn bounds(&self) -> Result<(i32, i32, i32, i32), PlatformError> {
        window_rect(self.hwnd)
    }

    /// Re-attaches ownership (`GWLP_HWNDPARENT`) and `HWND_BOTTOM` to a new `desktop_root_hwnd`.
    pub fn reattach_to_desktop_root(&mut self, new_root_hwnd: isize) -> Result<(), PlatformError> {
        self.desktop_root_hwnd = new_root_hwnd;
        // SAFETY: Updating `GWLP_HWNDPARENT` on a valid top-level `WS_POPUP` sets its owner.
        unsafe { SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, new_root_hwnd) };
        pin_above_desktop_root(self.hwnd)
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
        unsafe { SendMessageW(self.hwnd, WM_DPICHANGED, Some(wparam), Some(lparam)) };
        Ok(())
    }

    /// Sends `WM_CLOSE` to trigger graceful shutdown state.
    pub fn request_close(&self) {
        // SAFETY: `SendMessageW(WM_CLOSE)` on own `HWND` synchronously notifies `wndproc`.
        unsafe { SendMessageW(self.hwnd, WM_CLOSE, None, None) };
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
        self.state_ref().map_or((0, 96, 0, false), |s| {
            (
                s.dpi_changed_count,
                s.last_dpi,
                s.taskbar_created_count,
                s.close_requested,
            )
        })
    }

    fn state_ref(&self) -> Option<&WindowState> {
        // SAFETY: `GWLP_USERDATA` holds `Box<WindowState>` until `Drop` clears it.
        let ptr = unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) } as *const WindowState;
        // SAFETY: Non-null pointer originates from `Box::into_raw` and lives on this UI thread.
        unsafe { ptr.as_ref() }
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

impl Drop for DesktopLayerWindow {
    fn drop(&mut self) {
        // SAFETY: Read and clear `GWLP_USERDATA` before destroying the window.
        let ptr = unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) } as *mut WindowState;
        // SAFETY: Clearing `GWLP_USERDATA` prevents `wndproc` from accessing freed memory.
        unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
        // SAFETY: `self.hwnd` is owned by this struct and destroyed once here.
        let _ = unsafe { DestroyWindow(self.hwnd) };
        if !ptr.is_null() {
            // SAFETY: Reclaim `Box<WindowState>` allocated during `create`.
            let _ = unsafe { Box::from_raw(ptr) };
        }
        // SAFETY: `GetModuleHandleW(None)` retrieves the module handle used during registration.
        if let Ok(hinst) = unsafe { GetModuleHandleW(None) } {
            let cls = PCWSTR(self.class_name_w.as_ptr());
            // SAFETY: Unregister the unique window class created for this instance.
            let _ = unsafe { UnregisterClassW(cls, Some(hinst.into())) };
        }
    }
}

fn create_layer_hwnd(
    desktop_root_hwnd: isize,
    class_name_w: &[u16],
    cfg: &DesktopWindowConfig,
) -> Result<HWND, PlatformError> {
    let title_w: Vec<u16> = cfg.title.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `GetModuleHandleW(None)` retrieves the current executable module handle.
    let hinstance = unsafe { GetModuleHandleW(None) }
        .map_err(|e| PlatformError::OperationFailed(format!("GetModuleHandleW failed: {e}")))?;
    register_layer_class(hinstance.into(), class_name_w)?;
    // SAFETY: `"TaskbarCreated"` is a static null-terminated UTF-16 string.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let state_ptr = Box::into_raw(Box::new(WindowState {
        taskbar_created_msg,
        dpi_changed_count: 0,
        last_dpi: 96,
        taskbar_created_count: 0,
        close_requested: false,
    }));
    let owner = HWND(desktop_root_hwnd as *mut std::ffi::c_void);
    let cls = PCWSTR(class_name_w.as_ptr());
    // SAFETY: Class was registered above; `state_ptr` lives until `Drop` clears `GWLP_USERDATA`.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            cls,
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            cfg.x,
            cfg.y,
            cfg.width,
            cfg.height,
            Some(owner),
            None,
            Some(hinstance.into()),
            Some(state_ptr.cast()),
        )
    };
    match hwnd {
        Ok(h) if !h.0.is_null() => Ok(h),
        Ok(_) | Err(_) => {
            // SAFETY: Reclaim `state_ptr` and unregister class on creation failure.
            let _ = unsafe { Box::from_raw(state_ptr) };
            // SAFETY: `cls` was registered above.
            let _ = unsafe { UnregisterClassW(cls, Some(hinstance.into())) };
            Err(PlatformError::OperationFailed(
                "CreateWindowExW for DesktopLayerWindow failed".into(),
            ))
        }
    }
}

fn register_layer_class(
    hinstance: windows::Win32::Foundation::HINSTANCE,
    class_name_w: &[u16],
) -> Result<(), PlatformError> {
    let wc = WNDCLASSEXW {
        cbSize: u32::try_from(std::mem::size_of::<WNDCLASSEXW>())
            .map_err(|e| PlatformError::OperationFailed(format!("WNDCLASSEXW size: {e}")))?,
        lpfnWndProc: Some(layer_wndproc),
        hInstance: hinstance,
        lpszClassName: PCWSTR(class_name_w.as_ptr()),
        ..Default::default()
    };
    // SAFETY: `wc` is valid and `class_name_w` is null-terminated UTF-16.
    if unsafe { RegisterClassExW(&wc) } == 0 {
        return Err(PlatformError::OperationFailed(
            "RegisterClassExW failed".into(),
        ));
    }
    Ok(())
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
    if msg == WM_CREATE {
        // SAFETY: `lparam` points to `CREATESTRUCTW` during `WM_CREATE`.
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        // SAFETY: Stores `WindowState` pointer into `GWLP_USERDATA`.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize) };
        return LRESULT(0);
    }
    // SAFETY: `GWLP_USERDATA` holds either null or a live `WindowState` pointer.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowState;
    // SAFETY: Non-null pointer is valid while `DesktopLayerWindow` owns `hwnd`.
    if let Some(state) = unsafe { ptr.as_mut() } {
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
    state: &mut WindowState,
) -> LRESULT {
    if msg == state.taskbar_created_msg && state.taskbar_created_msg != 0 {
        state.taskbar_created_count = state.taskbar_created_count.saturating_add(1);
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
            state.dpi_changed_count = state.dpi_changed_count.saturating_add(1);
            state.last_dpi = dpi;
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
            state.close_requested = true;
            // SAFETY: Signals the message loop to exit cleanly.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            // SAFETY: Default window message handling.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
