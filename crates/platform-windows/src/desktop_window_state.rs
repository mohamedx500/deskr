//! Extracted configuration, window-procedure state, and message pumping for `DesktopLayerWindow`.

use std::cell::Cell;
use std::time::{Duration, Instant};

use deskr_platform::SurfacePresentationMode;
use windows::Win32::Foundation::{HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GWLP_USERDATA, GetClassNameW, GetWindowLongPtrW, MSG,
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    TranslateMessage,
};
use windows::core::BOOL;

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
    /// Optional rounded corner radius in pixels for `WM_NCHITTEST` pass-through (`0` = full rect).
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
    pub(crate) corner_radius_px: i32,
    pub(crate) dpi_changed_count: Cell<u32>,
    pub(crate) last_dpi: Cell<u32>,
    pub(crate) taskbar_created_count: Cell<u32>,
    pub(crate) close_requested: Cell<bool>,
    pub(crate) drag_drop_registered: Cell<bool>,
}

impl WindowState {
    pub(crate) const fn new(
        taskbar_created_msg: u32,
        presentation: SurfacePresentationMode,
        corner_radius_px: i32,
    ) -> Self {
        Self {
            taskbar_created_msg,
            presentation,
            corner_radius_px,
            dpi_changed_count: Cell::new(0),
            last_dpi: Cell::new(96),
            taskbar_created_count: Cell::new(0),
            close_requested: Cell::new(false),
            drag_drop_registered: Cell::new(false),
        }
    }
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
    if len > 0 {
        let cls = String::from_utf16_lossy(&buf[..len as usize]);
        if cls.starts_with("Deskr") {
            let count = lparam.0 as *mut usize;
            // SAFETY: `count` points to caller's stack `usize` during synchronous `EnumWindows`.
            unsafe {
                *count += 1;
            }
        }
    }
    BOOL(1)
}
