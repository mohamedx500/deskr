//! Standard focusable, resizable `WS_OVERLAPPEDWINDOW` host for `--center` Control Center.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ValidateRect,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT, WM_SIZE, WS_OVERLAPPEDWINDOW,
};
use windows::core::PCWSTR;

use crate::desktop_window::enable_per_monitor_dpi_v2;
use crate::desktop_window_state::pump_pending_messages;
use crate::win32_raii::{OwnedHwnd, RegisteredClass};

static CENTER_CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Window events emitted by [`CenterWindow`] to `deskr-center`.
#[derive(Debug, Clone, PartialEq)]
pub enum CenterWindowEvent {
    /// Client area resized (`width_px`, `height_px`, `dpi`).
    Resized {
        /// New client width in physical pixels.
        width_px: u32,
        /// New client height in physical pixels.
        height_px: u32,
        /// Current window DPI.
        dpi: u32,
    },
    /// Pointer moved inside client area in DIPs.
    PointerMoved {
        /// Client-local X in DIPs.
        x_dip: f32,
        /// Client-local Y in DIPs.
        y_dip: f32,
    },
    /// Primary mouse button clicked inside client area in DIPs.
    Clicked {
        /// Client-local X in DIPs.
        x_dip: f32,
        /// Client-local Y in DIPs.
        y_dip: f32,
    },
    /// Mouse wheel scrolled (`delta_y > 0` up).
    Wheel {
        /// Scroll delta in DIPs.
        delta_y: f32,
    },
    /// Local files or folders dropped onto Control Center (`WM_DROPFILES`).
    FilesDropped(Vec<PathBuf>),
    /// Window close requested (`WM_CLOSE` / `WM_DESTROY`).
    Closed,
}

struct CenterState {
    tx: mpsc::Sender<CenterWindowEvent>,
    last_dpi: Cell<u32>,
}

/// Focusable, resizable Win32 window hosting the `--center` Control Center UI.
pub struct CenterWindow {
    handle: OwnedHwnd,
    rx: mpsc::Receiver<CenterWindowEvent>,
    state: Rc<CenterState>,
}

impl CenterWindow {
    /// Creates and displays a standard `WS_OVERLAPPEDWINDOW` Control Center window scaled to initial DPI.
    pub fn create(title: &str, width_dip: i32, height_dip: i32) -> Result<Self, PlatformError> {
        enable_per_monitor_dpi_v2();
        let class_name = format!(
            "DeskrCenter_{}_{}",
            std::process::id(),
            CENTER_CLASS_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class = RegisteredClass::register(&class_name, center_wndproc)?;
        let hwnd = create_center_hwnd(
            class.hinstance(),
            class.class_pcwstr(),
            title,
            width_dip.max(640),
            height_dip.max(480),
        )?;
        let (tx, rx) = mpsc::channel();
        // SAFETY: `GetDpiForWindow` queries initial DPI for valid `hwnd`.
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        let (scaled_w, scaled_h) = initial_center_size_for_hwnd(hwnd, width_dip, height_dip, dpi);
        // SAFETY: Scales initial logical DIP dimensions to physical pixels before first show.
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                scaled_w,
                scaled_h,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        let state = Rc::new(CenterState {
            tx,
            last_dpi: Cell::new(dpi),
        });
        let handle = OwnedHwnd::attach_state(hwnd, class, &state);
        crate::center_window_drop::enable_file_drop(handle.hwnd());
        // SAFETY: Displays standard `--center` window activated for user interaction.
        let _ = unsafe { ShowWindow(handle.hwnd(), SW_SHOW) };
        Ok(Self { handle, rx, state })
    }

    /// Returns the raw `HWND` as `isize`.
    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.handle.hwnd().0 as isize
    }

    /// Returns `(client_width_px, client_height_px, dpi)`.
    #[must_use]
    pub fn client_size_and_dpi(&self) -> (u32, u32, u32) {
        let mut rect = RECT::default();
        // SAFETY: `rect` is a valid stack `RECT` for `GetClientRect`.
        let _ = unsafe { GetClientRect(self.handle.hwnd(), &raw mut rect) };
        let w = (rect.right - rect.left).max(1) as u32;
        let h = (rect.bottom - rect.top).max(1) as u32;
        (w, h, self.state.last_dpi.get().max(96))
    }

    /// Drains pending [`CenterWindowEvent`]s after pumping queued Win32 messages.
    pub fn drain_events(&self) -> Vec<CenterWindowEvent> {
        pump_pending_messages();
        self.rx.try_iter().collect()
    }

    /// Waits at `0.0%` idle CPU until input/window messages arrive or `timeout_ms` elapses.
    pub fn wait_for_messages(&self, timeout_ms: u32) {
        // SAFETY: Event-driven wait on `QS_ALLINPUT`; zero polling.
        let rc = unsafe {
            MsgWaitForMultipleObjectsEx(None, timeout_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        if rc == WAIT_OBJECT_0 {
            pump_pending_messages();
        }
    }
}

fn create_center_hwnd(
    hinstance: HINSTANCE,
    cls: PCWSTR,
    title: &str,
    width: i32,
    height: i32,
) -> Result<HWND, PlatformError> {
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: Standard focusable `WS_OVERLAPPEDWINDOW` created on UI thread.
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            cls,
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            width,
            height,
            None,
            None,
            Some(hinstance),
            None,
        )
    };
    match hwnd {
        Ok(h) if !h.0.is_null() => Ok(h),
        Ok(_) | Err(_) => Err(PlatformError::OperationFailed(
            "CreateWindowExW(CenterWindow) failed".into(),
        )),
    }
}

// SAFETY: Standard Win32 window procedure for `CenterWindow`.
unsafe extern "system" fn center_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        // SAFETY: Reclaims `Rc<CenterState>` once on window destruction.
        let ptr = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *const CenterState;
        if !ptr.is_null() {
            // SAFETY: `ptr` came from `Rc::into_raw`.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: Forward `WM_NCDESTROY`.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `GWLP_USERDATA` holds `CenterState` while window lives.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const CenterState;
    // SAFETY: Shared `&CenterState` on UI thread.
    if let Some(state) = unsafe { ptr.as_ref() } {
        return handle_center_msg(hwnd, msg, wparam, lparam, state);
    }
    // SAFETY: Default message processing.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn handle_center_msg(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    state: &CenterState,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            // SAFETY: Validates region so `WM_PAINT` does not spin.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            LRESULT(0)
        }
        WM_SIZE => {
            let w = u32::from((lparam.0 & 0xFFFF) as u16).max(1);
            let h = u32::from(((lparam.0 >> 16) & 0xFFFF) as u16).max(1);
            let _ = state.tx.send(CenterWindowEvent::Resized {
                width_px: w,
                height_px: h,
                dpi: state.last_dpi.get().max(96),
            });
            LRESULT(0)
        }
        WM_DPICHANGED => handle_center_dpi_changed(hwnd, wparam, lparam, state),
        WM_MOUSEMOVE | WM_LBUTTONDOWN => {
            emit_center_pointer(msg, lparam, state);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as f32 / 120.0 * 36.0;
            let _ = state.tx.send(CenterWindowEvent::Wheel { delta_y: delta });
            LRESULT(0)
        }
        WM_DROPFILES => {
            let paths = crate::center_window_drop::extract_dropped_paths(wparam);
            if !paths.is_empty() {
                let _ = state.tx.send(CenterWindowEvent::FilesDropped(paths));
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = state.tx.send(CenterWindowEvent::Closed);
            // SAFETY: Destroys only the Control Center window on close.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = state.tx.send(CenterWindowEvent::Closed);
            // SAFETY: Forward `WM_DESTROY`.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => {
            // SAFETY: Default message processing.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn handle_center_dpi_changed(
    hwnd: HWND,
    wparam: WPARAM,
    lparam: LPARAM,
    state: &CenterState,
) -> LRESULT {
    let dpi = u32::try_from((wparam.0 >> 16) & 0xFFFF)
        .unwrap_or(96)
        .max(96);
    state.last_dpi.set(dpi);
    if lparam.0 != 0 {
        // SAFETY: `lparam` points to the Win32-suggested `RECT` for `WM_DPICHANGED`.
        let rect = unsafe { &*(lparam.0 as *const RECT) };
        // SAFETY: Resizes and repositions `--center` to the OS-suggested DPI rect.
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                rect.left,
                rect.top,
                (rect.right - rect.left).max(1),
                (rect.bottom - rect.top).max(1),
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }
    LRESULT(0)
}

fn emit_center_pointer(msg: u32, lparam: LPARAM, state: &CenterState) {
    let scale = 96.0 / state.last_dpi.get().max(96) as f32;
    let x_dip = (lparam.0 & 0xFFFF) as i16 as f32 * scale;
    let y_dip = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 * scale;
    let ev = if msg == WM_LBUTTONDOWN {
        CenterWindowEvent::Clicked { x_dip, y_dip }
    } else {
        CenterWindowEvent::PointerMoved { x_dip, y_dip }
    };
    let _ = state.tx.send(ev);
}

/// Scales logical DIP dimensions for `dpi` and clamps them to the monitor work area.
#[must_use]
pub fn scale_and_clamp_center_size_px(
    width_dip: i32,
    height_dip: i32,
    dpi: u32,
    work_w_px: i32,
    work_h_px: i32,
) -> (i32, i32) {
    let eff_dpi = dpi.max(96);
    let raw_w = deskr_core::dip_to_px(width_dip.max(640) as f32, eff_dpi).max(640);
    let raw_h = deskr_core::dip_to_px(height_dip.max(480) as f32, eff_dpi).max(480);
    let max_w = work_w_px.max(640);
    let max_h = work_h_px.max(480);
    (raw_w.min(max_w), raw_h.min(max_h))
}

fn initial_center_size_for_hwnd(
    hwnd: HWND,
    width_dip: i32,
    height_dip: i32,
    dpi: u32,
) -> (i32, i32) {
    // SAFETY: `MonitorFromWindow` queries nearest monitor for valid `hwnd`.
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `mi` has `cbSize` set to `size_of::<MONITORINFO>()`.
    if unsafe { GetMonitorInfoW(hmon, &raw mut mi) }.as_bool() {
        let work_w = (mi.rcWork.right - mi.rcWork.left).max(640);
        let work_h = (mi.rcWork.bottom - mi.rcWork.top).max(480);
        return scale_and_clamp_center_size_px(width_dip, height_dip, dpi, work_w, work_h);
    }
    scale_and_clamp_center_size_px(width_dip, height_dip, dpi, i32::MAX, i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::scale_and_clamp_center_size_px;

    #[test]
    fn initial_center_size_scales_with_dpi_and_clamps_to_work_area() {
        assert_eq!(
            scale_and_clamp_center_size_px(880, 620, 96, 1920, 1040),
            (880, 620)
        );
        assert_eq!(
            scale_and_clamp_center_size_px(880, 620, 144, 1920, 1040),
            (1320, 930)
        );
        assert_eq!(
            scale_and_clamp_center_size_px(880, 620, 192, 1920, 1040),
            (1760, 1040)
        );
    }
}
