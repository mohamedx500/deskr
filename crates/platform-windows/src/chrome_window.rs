//! Reusable zero-injection Win32 topmost DirectComposition surface host for Deskr Taskbar & Start Menu.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Once;

use deskr_core::RectI32;
use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetWindowLongPtrW, HWND_TOPMOST, IDC_ARROW, LoadCursorW, RegisterClassExW, SW_HIDE,
    SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WA_INACTIVE, WM_ACTIVATE, WM_CHAR,
    WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_RBUTTONUP, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

static CHROME_CLASS_INIT: Once = Once::new();
const CHROME_CLASS_NAME: PCWSTR = w!("DeskrChromeSurface");

/// Input and focus events emitted by [`WindowsChromeWindow`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChromeWindowEvent {
    /// Pointer moved to surface-local logical DIP coordinates.
    MouseMove {
        /// Horizontal coordinate in DIPs.
        x_dip: f32,
        /// Vertical coordinate in DIPs.
        y_dip: f32,
    },
    /// Left click released at surface-local logical DIP coordinates.
    LeftClick {
        /// Horizontal coordinate in DIPs.
        x_dip: f32,
        /// Vertical coordinate in DIPs.
        y_dip: f32,
    },
    /// Right click released at surface-local logical DIP coordinates.
    RightClick {
        /// Horizontal coordinate in DIPs.
        x_dip: f32,
        /// Vertical coordinate in DIPs.
        y_dip: f32,
    },
    /// Printable Unicode character typed while focused (Start Menu instant search).
    CharInput(char),
    /// Virtual key pressed while focused (e.g. `VK_ESCAPE`, `VK_RETURN`, `VK_BACK`, arrows).
    KeyDown(u16),
    /// Window lost foreground activation (triggers outside-click dismiss for Start Menu).
    FocusLost,
}

struct ChromeWindowState {
    events: RefCell<Vec<ChromeWindowEvent>>,
}

/// Topmost tool-window DirectComposition surface for Deskr's Taskbar and Start Launcher.
pub struct WindowsChromeWindow {
    hwnd: HWND,
    no_activate: bool,
    visible: bool,
    bounds_px: RectI32,
    state: Rc<ChromeWindowState>,
}

impl WindowsChromeWindow {
    /// Creates a hidden borderless `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW` surface.
    pub fn new(title: &str, bounds_px: RectI32, no_activate: bool) -> Result<Self, PlatformError> {
        register_chrome_class();
        // SAFETY: Queries current module handle for window creation.
        let hinst = unsafe { GetModuleHandleW(None) }
            .map_err(|e| PlatformError::OperationFailed(format!("GetModuleHandleW: {e}")))?;
        let state = Rc::new(ChromeWindowState {
            events: RefCell::new(Vec::new()),
        });
        let raw_ptr = Rc::into_raw(Rc::clone(&state));
        let mut ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP;
        if no_activate {
            ex |= WS_EX_NOACTIVATE;
        }
        let w_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: Creates a borderless popup DirectComposition chrome surface with valid `raw_ptr`.
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                CHROME_CLASS_NAME,
                PCWSTR(w_title.as_ptr()),
                WS_POPUP,
                bounds_px.x,
                bounds_px.y,
                bounds_px.width.max(16),
                bounds_px.height.max(16),
                None,
                None,
                Some(hinst.into()),
                None,
            )
        };
        let Ok(hwnd) = hwnd else {
            // SAFETY: Reclaims `Rc` pointer when window creation failed.
            unsafe { drop(Rc::from_raw(raw_ptr)) };
            return Err(PlatformError::OperationFailed("CreateWindowExW(DeskrChromeSurface) failed".into()));
        };
        // SAFETY: Stores owned `Rc<ChromeWindowState>` raw pointer in `GWLP_USERDATA` (reclaimed on `WM_NCDESTROY`).
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize) };
        Ok(Self {
            hwnd,
            no_activate,
            visible: false,
            bounds_px,
            state,
        })
    }

    /// Raw Win32 HWND cast to `isize` for DirectComposition surface binding.
    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Current monitor DPI for this window (`96` fallback).
    #[must_use]
    pub fn dpi(&self) -> u32 {
        // SAFETY: Queries per-window DPI on a valid live `HWND`.
        let d = unsafe { GetDpiForWindow(self.hwnd) };
        if d == 0 { 96 } else { d }
    }

    /// Returns whether the window is currently visible.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Current physical pixel bounds.
    #[must_use]
    pub const fn bounds_px(&self) -> RectI32 {
        self.bounds_px
    }

    /// Updates physical pixel bounds and topmost Z-order cleanly.
    pub fn set_bounds_px(&mut self, rect: RectI32) {
        self.bounds_px = rect;
        let flags = if self.no_activate { SWP_NOACTIVATE } else { Default::default() };
        // SAFETY: Repositions live topmost chrome HWND cleanly.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                rect.x,
                rect.y,
                rect.width.max(16),
                rect.height.max(16),
                flags,
            )
        };
    }

    /// Shows or hides the window; when `activate == true`, focuses it for instant keyboard search.
    pub fn set_visible(&mut self, visible: bool, activate: bool) {
        self.visible = visible;
        // SAFETY: Updates window visibility on a valid live `HWND`.
        unsafe {
            if visible {
                if activate && !self.no_activate {
                    let _ = ShowWindow(self.hwnd, SW_SHOW);
                    let _ = SetForegroundWindow(self.hwnd);
                } else {
                    let _ = SetWindowPos(
                        self.hwnd,
                        Some(HWND_TOPMOST),
                        self.bounds_px.x,
                        self.bounds_px.y,
                        self.bounds_px.width.max(16),
                        self.bounds_px.height.max(16),
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                }
            } else {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    /// Drains all buffered pointer, keyboard, and focus events.
    pub fn drain_events(&self) -> Vec<ChromeWindowEvent> {
        std::mem::take(&mut *self.state.events.borrow_mut())
    }
}

impl Drop for WindowsChromeWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            // SAFETY: Destroys our owned window; `WM_NCDESTROY` reclaims `GWLP_USERDATA`.
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

fn register_chrome_class() {
    CHROME_CLASS_INIT.call_once(|| {
        // SAFETY: Registers a process-local WNDCLASSEXW once for chrome surfaces.
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(chrome_wnd_proc),
                hInstance: hinst.into(),
                hCursor: cursor,
                lpszClassName: CHROME_CLASS_NAME,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        }
    });
}

// SAFETY: Standard Win32 window procedure registered for `DeskrChromeSurface`.
unsafe extern "system" fn chrome_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reads `GWLP_USERDATA` installed by `WindowsChromeWindow::new`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const ChromeWindowState;
    if msg == WM_NCDESTROY {
        if !ptr.is_null() {
            // SAFETY: Clears pointer and drops the owned `Rc` once on window destruction.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Rc::from_raw(ptr));
            }
        }
        // SAFETY: Forwards `WM_NCDESTROY` to `DefWindowProcW`.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if !ptr.is_null() {
        // SAFETY: `ptr` remains live until `WM_NCDESTROY`.
        let st = unsafe { &*ptr };
        // SAFETY: Queries per-window DPI for coordinate scaling.
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32;
        let scale = 96.0 / dpi;
        let x_dip = ((lparam.0 & 0xFFFF) as i16) as f32 * scale;
        let y_dip = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 * scale;
        match msg {
            WM_MOUSEMOVE => st.events.borrow_mut().push(ChromeWindowEvent::MouseMove { x_dip, y_dip }),
            WM_LBUTTONUP => st.events.borrow_mut().push(ChromeWindowEvent::LeftClick { x_dip, y_dip }),
            WM_RBUTTONUP => st.events.borrow_mut().push(ChromeWindowEvent::RightClick { x_dip, y_dip }),
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32)
                    && !ch.is_control()
                {
                    st.events.borrow_mut().push(ChromeWindowEvent::CharInput(ch));
                }
            }
            WM_KEYDOWN => st.events.borrow_mut().push(ChromeWindowEvent::KeyDown((wparam.0 & 0xFFFF) as u16)),
            WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
                st.events.borrow_mut().push(ChromeWindowEvent::FocusLost);
            }
            _ => {}
        }
    }
    // SAFETY: Standard default message handler.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
