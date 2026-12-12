//! Session probes (UAC input desktop, RDP, EcoQoS, Virtual Desktops, Aero Peek, event-driven wait).

use std::sync::Arc;

use deskr_platform::{DesktopSessionProbe, DesktopSurfaceOps, PlatformError};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, HANDLE, HWND,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Graphics::Dwm::{DWMWA_EXCLUDED_FROM_PEEK, DwmSetWindowAttribute};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, GetUserObjectInformationW,
    OpenInputDesktop, UOI_NAME,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    ProcessPowerThrottling, SetProcessInformation,
};
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT,
    SM_REMOTESESSION,
};

use crate::WindowsDesktopHost;
use crate::desktop_surface::is_window_cloaked;
use crate::win32_raii::OwnedEvent;

/// Outcome of event-driven [`wait_for_events_or_deadline`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitOutcome {
    /// Win32 window messages are queued (`QS_ALLINPUT`).
    MessagesAvailable,
    /// Provided Win32 wakeup event handle was signaled.
    WakeupEventSignaled,
    /// Deadline elapsed with no events.
    Timeout,
}

/// Sets or clears `DWMWA_EXCLUDED_FROM_PEEK` on `hwnd` so Aero Peek does not ghost desktop boxes.
pub fn set_excluded_from_peek(hwnd: HWND, excluded: bool) -> Result<(), PlatformError> {
    let flag: u32 = u32::from(excluded);
    let size = u32::try_from(std::mem::size_of::<u32>())
        .map_err(|e| PlatformError::OperationFailed(format!("size_of overflow: {e}")))?;
    // SAFETY: `flag` is a 4-byte `BOOL`-compatible `u32` for `DWMWA_EXCLUDED_FROM_PEEK`.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_EXCLUDED_FROM_PEEK,
            (&raw const flag).cast(),
            size,
        )
    }
    .map_err(|e| {
        PlatformError::OperationFailed(format!("DwmSetWindowAttribute(EXCLUDED_FROM_PEEK): {e}"))
    })
}

/// Sets or clears `DWMWA_EXCLUDED_FROM_PEEK` on `raw_hwnd` via a safe `isize` wrapper.
pub fn set_excluded_from_peek_raw(raw_hwnd: isize, excluded: bool) -> Result<(), PlatformError> {
    set_excluded_from_peek(HWND(raw_hwnd as *mut std::ffi::c_void), excluded)
}

/// Checks whether the active input desktop is `Default` (returns `Ok(false)` on UAC secure desktop).
pub fn is_input_desktop_default() -> Result<bool, PlatformError> {
    let flags = DESKTOP_CONTROL_FLAGS(0);
    // SAFETY: `OpenInputDesktop` probes the current workstation's input desktop safely.
    let desk_res = unsafe { OpenInputDesktop(flags, false, DESKTOP_READOBJECTS) };
    let desk = match desk_res {
        Ok(h) => h,
        Err(err) if err.code() == ERROR_ACCESS_DENIED.into() => return Ok(false),
        Err(err) => {
            return Err(PlatformError::OperationFailed(format!(
                "OpenInputDesktop failed: {err}"
            )));
        }
    };

    let mut buf = [0u16; 128];
    let mut needed = 0u32;
    let byte_len = u32::try_from(std::mem::size_of_val(&buf))
        .map_err(|e| PlatformError::OperationFailed(format!("buffer size overflow: {e}")))?;
    // SAFETY: `desk` is open with `DESKTOP_READOBJECTS` and `buf` is valid writable memory.
    let res = unsafe {
        GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_NAME,
            Some(buf.as_mut_ptr().cast()),
            byte_len,
            Some(&mut needed),
        )
    };
    // SAFETY: `desk` was opened above and is closed unconditionally here.
    let _ = unsafe { CloseDesktop(desk) };
    res.map_err(|e| {
        PlatformError::OperationFailed(format!("GetUserObjectInformationW(UOI_NAME): {e}"))
    })?;

    let utf16_len = (needed as usize / 2).min(buf.len());
    let end = buf[..utf16_len]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(utf16_len);
    Ok(String::from_utf16_lossy(&buf[..end]).eq_ignore_ascii_case("Default"))
}

/// Returns `true` when running inside a Remote Desktop (RDP) terminal session.
#[must_use]
pub fn is_remote_session() -> bool {
    // SAFETY: `GetSystemMetrics(SM_REMOTESESSION)` has no preconditions.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

/// Enables or disables Windows EcoQoS (`ProcessPowerThrottling`) for the current process.
pub fn set_efficiency_mode(enabled: bool) -> Result<(), PlatformError> {
    let state_mask = if enabled {
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED
    } else {
        0
    };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: state_mask,
    };
    let size = u32::try_from(std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>())
        .map_err(|e| PlatformError::OperationFailed(format!("size_of overflow: {e}")))?;
    // SAFETY: `state` is properly versioned and sized for `ProcessPowerThrottling`.
    match unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast(),
            size,
        )
    } {
        Ok(()) => Ok(()),
        Err(e)
            if e.code() == ERROR_INVALID_PARAMETER.to_hresult()
                || e.code() == ERROR_NOT_SUPPORTED.to_hresult() =>
        {
            tracing::debug!(error = %e, "EcoQoS ProcessPowerThrottling unsupported on this Windows build");
            Ok(())
        }
        Err(e) => Err(PlatformError::OperationFailed(format!(
            "SetProcessInformation(PowerThrottling): {e}"
        ))),
    }
}

/// Checks whether `hwnd` resides on the currently active Virtual Desktop via `IVirtualDesktopManager`.
pub fn is_on_current_virtual_desktop(hwnd: HWND) -> Result<bool, PlatformError> {
    // SAFETY: Initializes COM STA if not already initialized on this UI thread.
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let should_uninit = hr.is_ok();
    let res = (|| -> Result<bool, PlatformError> {
        // SAFETY: `VirtualDesktopManager` is the documented Windows 10/11 COM coclass.
        let mgr: IVirtualDesktopManager = unsafe {
            CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL)
        }
        .map_err(|e| {
            PlatformError::OperationFailed(format!("CoCreateInstance(VirtualDesktopManager): {e}"))
        })?;
        // SAFETY: `IsWindowOnCurrentVirtualDesktop` safely queries a valid `HWND`.
        let on_desk = unsafe { mgr.IsWindowOnCurrentVirtualDesktop(hwnd) }.map_err(|e| {
            PlatformError::OperationFailed(format!("IsWindowOnCurrentVirtualDesktop: {e}"))
        })?;
        Ok(on_desk.as_bool())
    })();
    if should_uninit {
        // SAFETY: Balances `CoInitializeEx` above.
        unsafe { CoUninitialize() };
    }
    res
}

/// Waits at `0.0%` idle CPU via `MsgWaitForMultipleObjectsEx` for Win32 messages, `wake_event`, or `timeout_ms`.
pub fn wait_for_events_or_deadline(
    wake_event: Option<HANDLE>,
    timeout_ms: u32,
) -> Result<WaitOutcome, PlatformError> {
    let handles_buf;
    let handles: Option<&[HANDLE]> = if let Some(h) = wake_event {
        handles_buf = [h];
        Some(&handles_buf)
    } else {
        None
    };
    let count = handles.map_or(0, |s| s.len());
    // SAFETY: `handles` (if `Some`) contains valid waitable Win32 event handles for the duration of the wait.
    let rc = unsafe {
        MsgWaitForMultipleObjectsEx(handles, timeout_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
    };
    if rc == WAIT_TIMEOUT {
        return Ok(WaitOutcome::Timeout);
    }
    if rc.0 == WAIT_OBJECT_0.0 + count as u32 {
        return Ok(WaitOutcome::MessagesAvailable);
    }
    if count > 0 && rc == WAIT_OBJECT_0 {
        return Ok(WaitOutcome::WakeupEventSignaled);
    }
    Err(PlatformError::OperationFailed(format!(
        "MsgWaitForMultipleObjectsEx failed with code {}",
        rc.0
    )))
}

/// Safe event-driven wakeup handle wrapping a manual-reset Win32 event for `--host` UI loop.
pub struct HostWakeupSignal {
    event: Arc<OwnedEvent>,
}

impl HostWakeupSignal {
    /// Creates a new unsignaled manual-reset wakeup event.
    pub fn new() -> Result<Self, PlatformError> {
        Ok(Self {
            event: Arc::new(OwnedEvent::new_manual_reset(false)?),
        })
    }

    /// Returns a `Send + Sync` closure that wakes the `--host` `MsgWaitForMultipleObjectsEx` loop.
    #[must_use]
    pub fn notifier(&self) -> Arc<dyn Fn() + Send + Sync> {
        let ev = Arc::clone(&self.event);
        Arc::new(move || {
            let _ = ev.set();
        })
    }

    /// Waits at `0.0%` idle CPU for Win32 messages, wakeup signal, or `timeout_ms`.
    pub fn wait(&self, timeout_ms: u32) -> Result<WaitOutcome, PlatformError> {
        let outcome = wait_for_events_or_deadline(Some(self.event.raw()), timeout_ms)?;
        if outcome == WaitOutcome::WakeupEventSignaled {
            let _ = self.event.reset();
        }
        Ok(outcome)
    }
}

impl DesktopSurfaceOps for WindowsDesktopHost {
    fn set_excluded_from_peek(&self, hwnd: isize, excluded: bool) -> Result<(), PlatformError> {
        set_excluded_from_peek(HWND(hwnd as *mut std::ffi::c_void), excluded)
    }

    fn is_on_current_virtual_desktop(&self, hwnd: isize) -> Result<bool, PlatformError> {
        is_on_current_virtual_desktop(HWND(hwnd as *mut std::ffi::c_void))
    }

    fn is_window_cloaked(&self, hwnd: isize) -> Result<bool, PlatformError> {
        is_window_cloaked(HWND(hwnd as *mut std::ffi::c_void))
    }
}

impl DesktopSessionProbe for WindowsDesktopHost {
    fn is_input_desktop_default(&self) -> Result<bool, PlatformError> {
        is_input_desktop_default()
    }

    fn is_remote_session(&self) -> bool {
        is_remote_session()
    }

    fn set_efficiency_mode(&self, enabled: bool) -> Result<(), PlatformError> {
        set_efficiency_mode(enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn efficiency_mode_and_remote_session_do_not_error() {
        let _remote = is_remote_session();
        assert!(set_efficiency_mode(true).is_ok());
        assert!(set_efficiency_mode(false).is_ok());
    }

    #[test]
    fn event_driven_wait_returns_timeout_cleanly() {
        let outcome = wait_for_events_or_deadline(None, 0);
        assert!(matches!(
            outcome,
            Ok(WaitOutcome::Timeout | WaitOutcome::MessagesAvailable)
        ));
    }
}
