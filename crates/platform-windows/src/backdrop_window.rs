//! Event-driven `CS_DBLCLKS` empty-desktop backdrop window (zero `WH_MOUSE_LL`, zero idle wakeups).

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use deskr_core::RectI32;
use deskr_platform::{HostInputEvent, PlatformError};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, GWLP_HWNDPARENT, GWLP_USERDATA, GetWindowLongPtrW,
    HWND_BOTTOM, MA_NOACTIVATE, RegisterClassExW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, UnregisterClassW, WINDOWPOS,
    WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP,
    WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_POPUP,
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
    // SAFETY: Creates non-activating transparent backdrop owned by `desktop_root_hwnd`.
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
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
    })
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
    if let Some(state) = unsafe { ptr.as_ref() } {
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_PAINT => {
                // SAFETY: Validates region so `WM_PAINT` does not spin.
                let _ = unsafe { ValidateRect(Some(hwnd), None) };
                return LRESULT(0);
            }
            WM_WINDOWPOSCHANGING => {
                // SAFETY: `lparam` points to mutable `WINDOWPOS`.
                let wp = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
                if (wp.flags & SWP_NOZORDER).0 == 0 {
                    wp.hwndInsertAfter = HWND_BOTTOM;
                }
                return LRESULT(0);
            }
            WM_LBUTTONDBLCLK => {
                emit_backdrop(state, HostInputEvent::BackdropDoubleClick);
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let mut pt = windows::Win32::Foundation::POINT::default();
                let _ =
                    // SAFETY: Queries cursor screen position for context menu.
                    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&raw mut pt) };
                emit_backdrop(
                    state,
                    HostInputEvent::BackdropContextMenu {
                        screen_x: pt.x,
                        screen_y: pt.y,
                    },
                );
                return LRESULT(0);
            }
            _ => {}
        }
    }
    // SAFETY: Default message processing.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn emit_backdrop(state: &BackdropState, ev: HostInputEvent) {
    if state.tx.send(ev).is_ok()
        && let Some(wake) = &state.wakeup
    {
        wake();
    }
}
