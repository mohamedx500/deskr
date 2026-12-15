//! Event-driven `CS_DBLCLKS` empty-desktop backdrop window (zero `WH_MOUSE_LL`, zero idle wakeups).

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use deskr_core::{MonitorDescriptor, RectI32};
use deskr_platform::{HostInputEvent, PlatformError};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_F5;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, GWLP_HWNDPARENT, GWLP_USERDATA, GetWindowLongPtrW,
    HWND_BOTTOM, IsWindow, IsWindowVisible, LWA_ALPHA, MA_NOACTIVATE, RegisterClassExW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, UnregisterClassW, WINDOWPOS,
    WM_CONTEXTMENU, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_MOUSEACTIVATE,
    WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_WINDOWPOSCHANGING, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

static BACKDROP_COUNTER: AtomicU64 = AtomicU64::new(1);

struct BackdropState {
    tx: mpsc::Sender<HostInputEvent>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// Transparent desktop-layer `CS_DBLCLKS` surface catching double-clicks on empty desktop.
///
/// Only active when native desktop icons are hidden (`hide_desktop_icons == true`), so it
/// never steals clicks from native `SysListView32` icons when `hide_desktop_icons == false`.
pub struct DesktopBackdropWindow {
    hwnd: HWND,
    class_atom: u16,
    class_w: Vec<u16>,
    hinstance: HINSTANCE,
    _state_attached: bool,
}

impl DesktopBackdropWindow {
    /// Creates an owned `WS_EX_NOREDIRECTIONBITMAP` backdrop window at `HWND_BOTTOM`.
    pub fn create(
        desktop_root_hwnd: isize,
        bounds: RectI32,
        tx: mpsc::Sender<HostInputEvent>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, PlatformError> {
        let name = format!(
            "DeskrBackdrop_{}_{}",
            std::process::id(),
            BACKDROP_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: Queries current module `HINSTANCE` for window class registration.
        let hmod = unsafe { GetModuleHandleW(None) }
            .map_err(|e| PlatformError::OperationFailed(format!("GetModuleHandleW: {e}")))?;
        let hinstance = HINSTANCE(hmod.0);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(backdrop_wndproc),
            hInstance: hinstance,
            hCursor: crate::win32_raii::load_arrow_cursor(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        // SAFETY: `wc` is valid with `CS_DBLCLKS` and static `backdrop_wndproc`.
        let atom = unsafe { RegisterClassExW(&wc) };
        if atom == 0 {
            return Err(PlatformError::OperationFailed(
                "RegisterClassExW(Backdrop) failed".into(),
            ));
        }
        let hwnd = create_backdrop_hwnd(desktop_root_hwnd, bounds, hinstance, &class_w)?;
        let _ = crate::desktop_session::set_excluded_from_peek(hwnd, true);
        let state = Rc::new(BackdropState { tx, wakeup });
        // SAFETY: Stores `Rc::into_raw` on `hwnd`; reclaimed in `WM_NCDESTROY`.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(state) as isize) };
        // SAFETY: Pins backdrop at `HWND_BOTTOM` immediately above `desktop_root_hwnd`.
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
        Ok(Self {
            hwnd,
            class_atom: atom,
            class_w,
            hinstance,
            _state_attached: true,
        })
    }

    /// Returns the raw `HWND` value as `isize`.
    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Returns `true` if the backdrop window handle is live and visible for empty-desktop clicks.
    #[must_use]
    pub fn is_valid_and_visible(&self) -> bool {
        // SAFETY: `IsWindow` and `IsWindowVisible` safely inspect `self.hwnd`.
        unsafe { IsWindow(Some(self.hwnd)).as_bool() && IsWindowVisible(self.hwnd).as_bool() }
    }

    /// Repositions the backdrop across monitor/work-area changes while keeping `HWND_BOTTOM`.
    pub fn reposition_px(&self, bounds: RectI32) {
        // SAFETY: `self.hwnd` is valid on the owning UI thread.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_BOTTOM),
                bounds.x,
                bounds.y,
                bounds.width.max(1),
                bounds.height.max(1),
                SWP_NOACTIVATE,
            )
        };
    }

    /// Pins the backdrop to `HWND_BOTTOM` so all box and overlay surfaces remain above it.
    pub fn pin_bottom(&self) {
        // SAFETY: `self.hwnd` is valid on the owning UI thread; `HWND_BOTTOM` keeps backdrop below boxes.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
    }

    /// Re-attaches ownership to a refreshed `desktop_root_hwnd` after Explorer restart.
    pub fn reattach(&self, desktop_root_hwnd: isize) {
        // SAFETY: Updates `GWLP_HWNDPARENT` and pins at `HWND_BOTTOM`.
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, desktop_root_hwnd);
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

fn create_backdrop_hwnd(
    desktop_root_hwnd: isize,
    bounds: RectI32,
    hinstance: HINSTANCE,
    class_w: &[u16],
) -> Result<HWND, PlatformError> {
    let owner = HWND(desktop_root_hwnd as *mut std::ffi::c_void);
    // SAFETY: Creates non-activating `WS_EX_LAYERED` backdrop (`alpha = 1`) so DWM hit-tests empty desktop clicks.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            PCWSTR(class_w.as_ptr()),
            w!("deskr_backdrop"),
            WS_POPUP,
            bounds.x,
            bounds.y,
            bounds.width.max(1),
            bounds.height.max(1),
            Some(owner),
            None,
            Some(hinstance),
            None,
        )
    }
    .map_err(|e| {
        // SAFETY: Unregisters class if window creation failed.
        let _ = unsafe { UnregisterClassW(PCWSTR(class_w.as_ptr()), Some(hinstance)) };
        PlatformError::OperationFailed(format!("CreateWindowExW(Backdrop): {e}"))
    })?;
    // SAFETY: Alpha `1` (`0.39%`) is visually imperceptible while keeping Win32/DWM hit-testing opaque (`HTCLIENT`).
    let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA) };
    Ok(hwnd)
}

impl Drop for DesktopBackdropWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            // SAFETY: Destroys owned `HWND` cleanly (`WM_NCDESTROY` frees `Rc<BackdropState>`).
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(self.hwnd) };
        }
        if self.class_atom != 0 {
            let _ =
                // SAFETY: Unregisters temporary class after `DestroyWindow`.
                unsafe { UnregisterClassW(PCWSTR(self.class_w.as_ptr()), Some(self.hinstance)) };
        }
    }
}

// SAFETY: Standard Win32 window procedure for `DesktopBackdropWindow`.
unsafe extern "system" fn backdrop_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_DESTROY {
        crate::ole_drop_target::revoke_drag_drop_if_registered(hwnd);
    }
    if msg == WM_NCDESTROY {
        // SAFETY: Clears `GWLP_USERDATA` and reclaims `Rc<BackdropState>` once.
        let ptr = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *const BackdropState;
        if !ptr.is_null() {
            // SAFETY: `ptr` came from `Rc::into_raw`.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: Forward `WM_NCDESTROY`.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `GWLP_USERDATA` holds `BackdropState` on this UI thread.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const BackdropState;
    // SAFETY: Shared `&BackdropState` on UI thread.
    if let Some(state) = unsafe { ptr.as_ref() }
        && let Some(res) = handle_backdrop_msg(hwnd, msg, wparam, lparam, state)
    {
        return res;
    }
    // SAFETY: Default message processing.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn handle_backdrop_msg(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    state: &BackdropState,
) -> Option<LRESULT> {
    match msg {
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_SETCURSOR => crate::win32_raii::handle_client_setcursor(lparam),
        WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
        WM_PAINT => {
            // SAFETY: Validates region so `WM_PAINT` does not spin.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            Some(LRESULT(0))
        }
        WM_WINDOWPOSCHANGING => {
            // SAFETY: `lparam` points to mutable `WINDOWPOS`.
            let wp = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            if (wp.flags & SWP_NOZORDER).0 == 0 {
                wp.hwndInsertAfter = HWND_BOTTOM;
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONDBLCLK => {
            emit_backdrop(state, HostInputEvent::BackdropDoubleClick);
            Some(LRESULT(0))
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_F5.0 => {
            emit_backdrop(state, HostInputEvent::DesktopRefreshRequested);
            Some(LRESULT(0))
        }
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            if msg == WM_CONTEXTMENU && lparam.0 != -1 {
                return Some(LRESULT(0));
            }
            let mut pt = windows::Win32::Foundation::POINT::default();
            // SAFETY: Queries cursor screen position for context menu.
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&raw mut pt) };
            emit_backdrop(
                state,
                HostInputEvent::BackdropContextMenu {
                    screen_x: pt.x,
                    screen_y: pt.y,
                },
            );
            Some(LRESULT(0))
        }
        _ => None,
    }
}

fn emit_backdrop(state: &BackdropState, ev: HostInputEvent) {
    if state.tx.send(ev).is_ok()
        && let Some(wake) = &state.wakeup
    {
        wake();
    }
}

/// Computes the union bounding rect across all monitor work areas for multi-monitor backdrop coverage.
#[must_use]
pub fn virtual_work_area(monitors: &[MonitorDescriptor]) -> Option<RectI32> {
    let first = monitors.first()?;
    let (mut l, mut t, mut r, mut b) = (
        first.work_area_px.x,
        first.work_area_px.y,
        first.work_area_px.x + first.work_area_px.width,
        first.work_area_px.y + first.work_area_px.height,
    );
    for m in monitors.iter().skip(1) {
        l = l.min(m.work_area_px.x);
        t = t.min(m.work_area_px.y);
        r = r.max(m.work_area_px.x + m.work_area_px.width);
        b = b.max(m.work_area_px.y + m.work_area_px.height);
    }
    Some(RectI32::new(l, t, (r - l).max(1), (b - t).max(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_work_area_unions_all_monitors() {
        let mons = vec![
            MonitorDescriptor {
                stable_id: "M1".into(),
                bounds_px: RectI32::new(0, 0, 1920, 1080),
                work_area_px: RectI32::new(0, 0, 1920, 1032),
                dpi: 96,
                is_primary: true,
            },
            MonitorDescriptor {
                stable_id: "M2".into(),
                bounds_px: RectI32::new(-1920, 0, 1920, 1200),
                work_area_px: RectI32::new(-1920, 0, 1920, 1152),
                dpi: 120,
                is_primary: false,
            },
        ];
        assert_eq!(
            virtual_work_area(&mons),
            Some(RectI32::new(-1920, 0, 3840, 1152))
        );
    }

    #[test]
    fn backdrop_window_is_valid_visible_and_emits_double_click() {
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetLayeredWindowAttributes, LAYERED_WINDOW_ATTRIBUTES_FLAGS, SendMessageW,
        };
        let _zlock = crate::desktop_zorder::lock_live_zorder_test();
        let root =
            crate::desktop_hierarchy::detect_desktop_hierarchy().map_or(0, |h| h.desktop_root_hwnd);
        let (tx, rx) = mpsc::channel();
        let bd =
            DesktopBackdropWindow::create(root, RectI32::new(-32_000, -32_000, 64, 64), tx, None)
                .expect("backdrop");
        assert!(bd.is_valid_and_visible());
        let raw = HWND(bd.raw_hwnd() as *mut std::ffi::c_void);
        // SAFETY: Queries read-only extended styles on our own live test backdrop HWND.
        let ex = unsafe { GetWindowLongPtrW(raw, GWL_EXSTYLE) } as u32;
        assert_ne!(ex & WS_EX_LAYERED.0, 0, "backdrop must be WS_EX_LAYERED");
        let (mut cr, mut alpha, mut flags) = (COLORREF(0), 0u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        // SAFETY: Reads layered alpha attribute from our own live test backdrop HWND.
        let got = unsafe {
            GetLayeredWindowAttributes(
                raw,
                Some(&raw mut cr),
                Some(&raw mut alpha),
                Some(&raw mut flags),
            )
        };
        assert!(
            got.is_ok() && flags == LWA_ALPHA && alpha == 1,
            "backdrop must keep LWA_ALPHA=1 so it never occludes wallpaper (flags={flags:?}, alpha={alpha})"
        );
        // SAFETY: Synthetic `WM_LBUTTONDBLCLK` on our own test backdrop HWND verifies routing.
        unsafe { SendMessageW(raw, WM_LBUTTONDBLCLK, None, None) };
        assert!(matches!(
            rx.try_recv().ok(),
            Some(HostInputEvent::BackdropDoubleClick)
        ));
    }
}
