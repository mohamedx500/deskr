//! Win32 message-pumping and desktop window counting helpers re-exported by [`crate::desktop_window_state`].

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetClassNameW, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT, TranslateMessage,
};
use windows::core::BOOL;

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
        unsafe {
            *count += 1;
        }
    }
    BOOL(1)
}
