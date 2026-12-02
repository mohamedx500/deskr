//! Extracted configuration, window-procedure state, hit-testing, and message pumping for `DesktopLayerWindow`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use deskr_core::RectI32;
use deskr_platform::{AccessibleSurfaceRole, DesktopLifecycleEvent, SurfacePresentationMode};
use windows::Win32::Foundation::{
    HWND, LPARAM, LRESULT, RECT, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GWLP_USERDATA, GetClassNameW,
    GetWindowLongPtrW, GetWindowRect, HTCLIENT, HTTRANSPARENT, HWND_BOTTOM, MSG,
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos,
    TranslateMessage, WINDOWPOS, WM_ACTIVATE, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_WINDOWPOSCHANGING,
};
use windows::core::BOOL;

use crate::desktop_window_pointer::{
    WindowInputState, handle_pointer_and_key_msg, nchittest_animated_height,
};

/// Configuration for creating a desktop-layer surface window.
#[derive(Debug, Clone)]
pub struct DesktopWindowConfig {
    /// Window title (for diagnostics only; `WS_POPUP` has no titlebar).
    pub title: String,
    /// Initial X coordinate in screen pixels.
    pub x: i32,
    /// Initial Y coordinate in screen pixels.
    pub y: i32,
    /// Initial width in physical pixels.
    pub width: i32,
    /// Initial height in physical pixels.
    pub height: i32,
    /// Presentation mode (`LayeredBitmap` vs `DirectComposition`).
    pub presentation: SurfacePresentationMode,
    /// Optional rounded corner radius in 96-DPI pixels for `WM_NCHITTEST` pass-through (`0` = full rect).
    pub corner_radius_px: i32,
}

impl Default for DesktopWindowConfig {
    fn default() -> Self {
        Self {
            title: "deskr_s1_box".into(),
            x: 120,
            y: 120,
            width: 320,
            height: 220,
            presentation: SurfacePresentationMode::LayeredBitmap,
            corner_radius_px: 0,
        }
    }
}

pub(crate) struct WindowState {
    pub(crate) taskbar_created_msg: u32,
    pub(crate) presentation: SurfacePresentationMode,
    pub(crate) base_corner_radius_96dpi: i32,
    pub(crate) corner_radius_px: Cell<i32>,
    pub(crate) dpi_changed_count: Cell<u32>,
    pub(crate) last_dpi: Cell<u32>,
    pub(crate) taskbar_created_count: Cell<u32>,
    pub(crate) close_requested: Cell<bool>,
    pub(crate) drag_drop_registered: Cell<bool>,
    pub(crate) pinning_bottom: Cell<bool>,
    pub(crate) last_visible: Cell<Option<bool>>,
    pub(crate) passthrough_outside_hit_rects: Cell<bool>,
    pub(crate) hit_rects: RefCell<Vec<RectI32>>,
    pub(crate) lifecycle_tx: RefCell<Option<mpsc::Sender<DesktopLifecycleEvent>>>,
    pub(crate) wakeup: RefCell<Option<Arc<dyn Fn() + Send + Sync>>>,
    pub(crate) input: WindowInputState,
    pub(crate) a11y: crate::uia_provider::AccessibleWindowState,
}

impl WindowState {
    pub(crate) fn new(
        taskbar_created_msg: u32,
        presentation: SurfacePresentationMode,
        corner_radius_px: i32,
        title: &str,
    ) -> Self {
        Self {
            taskbar_created_msg,
            presentation,
            base_corner_radius_96dpi: corner_radius_px.max(0),
            corner_radius_px: Cell::new(corner_radius_px.max(0)),
            dpi_changed_count: Cell::new(0),
            last_dpi: Cell::new(96),
            taskbar_created_count: Cell::new(0),
            close_requested: Cell::new(false),
            drag_drop_registered: Cell::new(false),
            pinning_bottom: Cell::new(false),
            last_visible: Cell::new(None),
            passthrough_outside_hit_rects: Cell::new(false),
            hit_rects: RefCell::new(Vec::new()),
            lifecycle_tx: RefCell::new(None),
            wakeup: RefCell::new(None),
            input: WindowInputState::new(),
            a11y: crate::uia_provider::AccessibleWindowState::new(
                AccessibleSurfaceRole::DesktopBox,
                title,
                "deskr.surface",
            ),
        }
    }

    pub(crate) fn emit_lifecycle(&self, event: DesktopLifecycleEvent) {
        if let Some(tx) = self.lifecycle_tx.borrow().as_ref()
            && tx.send(event).is_ok()
            && let Some(wake) = self.wakeup.borrow().as_ref()
        {
            wake();
        }
    }
}

/// Scales a 96-DPI corner radius cleanly for `dpi`.
#[must_use]
pub const fn scale_corner_radius_for_dpi(base_96dpi: i32, dpi: u32) -> i32 {
    if base_96dpi <= 0 {
        return 0;
    }
    let eff = if dpi < 48 { 96 } else { dpi as i32 };
    ((base_96dpi * eff) + 48) / 96
}

pub(crate) fn set_drag_drop_registered(hwnd: HWND, registered: bool) -> bool {
    // SAFETY: `GWLP_USERDATA` holds either null or a live `Rc<WindowState>` pointer.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowState;
    // SAFETY: Shared `&WindowState` safely updates `Cell<bool>` on the owning UI thread.
    if let Some(state) = unsafe { ptr.as_ref() } {
        state.drag_drop_registered.replace(registered)
    } else {
        false
    }
}

pub(crate) fn handle_layer_nchittest(hwnd: HWND, lparam: LPARAM, state: &WindowState) -> LRESULT {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid writable `RECT`.
    if unsafe { GetWindowRect(hwnd, &raw mut rect) }.is_err() {
        return LRESULT(HTCLIENT as isize);
    }
    let sx = (lparam.0 & 0xFFFF) as i16 as i32;
    let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let lx = sx - rect.left;
    let ly = sy - rect.top;

    if let Some(res) = nchittest_animated_height(ly, &state.input) {
        return res;
    }
    if state.passthrough_outside_hit_rects.get() {
        let rects = state.hit_rects.borrow();
        let hit = rects
            .iter()
            .any(|r| lx >= r.x && ly >= r.y && lx < r.x + r.width && ly < r.y + r.height);
        return LRESULT(if hit {
            HTCLIENT as isize
        } else {
            HTTRANSPARENT as isize
        });
    }

    let radius = state.corner_radius_px.get();
    if state.presentation == SurfacePresentationMode::DirectComposition && radius > 0 {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if point_outside_rounded_corners(lx, ly, w, h, radius) {
            return LRESULT(HTTRANSPARENT as isize);
        }
    }
    LRESULT(HTCLIENT as isize)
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

/// Returns the Win32 OS thread ID of the calling thread.
#[must_use]
pub fn current_os_thread_id() -> u32 {
    // SAFETY: `GetCurrentThreadId` has no preconditions.
    unsafe { GetCurrentThreadId() }
}

/// Blocks event-driven via `MsgWaitForMultipleObjectsEx` for `duration`, returning message wakeups.
pub fn wait_idle_pumping_messages(duration: Duration) -> u32 {
    pump_pending_messages();
    let start = Instant::now();
    let mut wakeups = 0u32;
    while start.elapsed() < duration {
        let rem = duration.saturating_sub(start.elapsed());
        let ms = u32::try_from(rem.as_millis()).unwrap_or(u32::MAX);
        if ms == 0 {
            break;
        }
        // SAFETY: Waits cleanly at 0% CPU until `QS_ALLINPUT` arrives or `ms` elapses.
        let rc = unsafe { MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        if rc == WAIT_TIMEOUT {
            break;
        }
        if rc == WAIT_OBJECT_0 {
            wakeups = wakeups.saturating_add(1);
            pump_pending_messages();
        }
    }
    wakeups
}

/// Counts top-level windows whose class name starts with `"Deskr"` on the current thread desktop.
#[must_use]
pub fn count_deskr_windows_on_current_desktop() -> usize {
    let mut count = 0usize;
    let ptr = (&raw mut count) as isize;
    // SAFETY: `enum_deskr_class_proc` mutates `count` solely during synchronous `EnumWindows`.
    let _ = unsafe { EnumWindows(Some(enum_deskr_class_proc), LPARAM(ptr)) };
    count
}
// SAFETY: Called synchronously by `EnumWindows` with `LPARAM` pointing to `usize` counter.
unsafe extern "system" fn enum_deskr_class_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut buf = [0u16; 64];
    // SAFETY: `buf` is a writable stack buffer for the class name.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len > 0 && String::from_utf16_lossy(&buf[..len as usize]).starts_with("Deskr") {
        let count = lparam.0 as *mut usize;
        // SAFETY: `count` points to caller's stack `usize` during synchronous `EnumWindows`.
        unsafe { *count += 1; }
    }
    BOOL(1)
}

// SAFETY: Standard Win32 window procedure invoked by `DispatchMessageW` / `SendMessageW`.
pub(crate) unsafe extern "system" fn layer_wndproc(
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
        if let Some(res) =
            crate::uia_provider::try_handle_wm_getobject(hwnd, msg, wparam, lparam, &state.a11y)
        {
            return res;
        }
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
    if msg == WM_SETCURSOR && let Some(res) = crate::win32_raii::handle_client_setcursor(lparam) {
        return res;
    }
    if let Some(res) = handle_pointer_and_key_msg(hwnd, msg, wparam, lparam, &state.input) {
        return res;
    }
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT if state.presentation == SurfacePresentationMode::DirectComposition => {
            // SAFETY: Validates the update region so DWM/Win32 does not spin `WM_PAINT`.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            LRESULT(0)
        }
        WM_NCHITTEST => handle_layer_nchittest(hwnd, lparam, state),
        WM_ACTIVATE if (wparam.0 & 0xFFFF) != 0 => {
            state.emit_lifecycle(DesktopLifecycleEvent::ForegroundOrMinimizeEnded);
            // SAFETY: Allow focus to settle while scheduling immediate bottom Z-order restack.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_WINDOWPOSCHANGING => clamp_windowpos_bottom(lparam, state),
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

fn clamp_windowpos_bottom(lparam: LPARAM, state: &WindowState) -> LRESULT {
    // SAFETY: `lparam` points to mutable `WINDOWPOS` during `WM_WINDOWPOSCHANGING`.
    let wp = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
    let z_or_show = (wp.flags & SWP_NOZORDER).0 == 0 || (wp.flags & SWP_SHOWWINDOW).0 != 0;
    if z_or_show && !state.pinning_bottom.get() {
        wp.flags &= !SWP_NOZORDER;
        wp.flags |= SWP_NOACTIVATE;
        wp.hwndInsertAfter = HWND_BOTTOM;
        state.emit_lifecycle(DesktopLifecycleEvent::ForegroundOrMinimizeEnded);
    }
    LRESULT(0)
}

fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM, state: &WindowState) -> LRESULT {
    let dpi = u32::try_from((wparam.0 >> 16) & 0xFFFF).unwrap_or(96);
    state.dpi_changed_count.set(state.dpi_changed_count.get().saturating_add(1));
    state.last_dpi.set(dpi);
    state.input.last_dpi.set(dpi);
    state.corner_radius_px.set(scale_corner_radius_for_dpi(state.base_corner_radius_96dpi, dpi));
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
    state.emit_lifecycle(DesktopLifecycleEvent::DpiChanged {
        hwnd: hwnd.0 as isize,
        dpi,
        rect_px: RectI32 {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        },
    });
    LRESULT(0)
}
