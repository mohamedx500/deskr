//! Opt-in zero-hook click-ripple and spotlight cursor overlay (`RIDEV_INPUTSINK`, `0` cost when off).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW,
    KillTimer, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SetTimer, SetWindowLongPtrW, ShowWindow,
    WM_INPUT, WM_NCDESTROY, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::layered_dib::LayeredDibSurface;

const OVERLAY_EDGE_PX: i32 = 96;
const RIPPLE_TIMER_ID: usize = 0xC050;
const RIPPLE_DURATION_MS: f32 = 180.0;
const RI_MOUSE_LEFT_DOWN: u16 = 0x0001;
const RI_MOUSE_RIGHT_DOWN: u16 = 0x0004;
static OVERLAY_CLASS: OnceLock<Result<(), String>> = OnceLock::new();

struct OverlayInner {
    dib: LayeredDibSurface,
    pixels: Vec<u8>,
    ripple_enabled: bool,
    spotlight_enabled: bool,
    accent_rgb: u32,
    ripple_started: Option<Instant>,
    timer_armed: bool,
}

/// Opt-in click-through layered cursor feedback window (`None` when both toggles are `false`).
pub struct WindowsCursorOverlay {
    hwnd: HWND,
    inner: Rc<RefCell<OverlayInner>>,
}

impl WindowsCursorOverlay {
    /// Creates the opt-in overlay and registers `RIDEV_INPUTSINK` mouse notifications.
    pub fn create(
        ripple_enabled: bool,
        spotlight_enabled: bool,
        accent_rgb: u32,
    ) -> Result<Self, PlatformError> {
        ensure_overlay_class()?;
        // SAFETY: Retrieves current EXE module `HINSTANCE`.
        let hmod = unsafe { GetModuleHandleW(None) }
            .map_err(|e| PlatformError::OperationFailed(format!("GetModuleHandleW: {e}")))?;
        let inner = Rc::new(RefCell::new(OverlayInner {
            dib: LayeredDibSurface::create(OVERLAY_EDGE_PX, OVERLAY_EDGE_PX)?,
            pixels: vec![0u8; (OVERLAY_EDGE_PX * OVERLAY_EDGE_PX * 4) as usize],
            ripple_enabled,
            spotlight_enabled,
            accent_rgb,
            ripple_started: None,
            timer_armed: false,
        }));
        let ex =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        // SAFETY: Creates click-through non-activating popup window owned by UI thread.
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                overlay_class_name(),
                w!("deskr_cursor_overlay"),
                WS_POPUP,
                -32_000,
                -32_000,
                OVERLAY_EDGE_PX,
                OVERLAY_EDGE_PX,
                None,
                None,
                Some(HINSTANCE(hmod.0)),
                None,
            )
        }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateWindowExW(overlay): {e}")))?;
        let raw_ptr = Rc::into_raw(Rc::clone(&inner));
        // SAFETY: Stores `Rc<RefCell<OverlayInner>>` in `GWLP_USERDATA`; reclaimed in `WM_NCDESTROY`.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize) };
        crate::raw_input_coord::set_overlay_mouse_hwnd(hwnd);
        register_mouse_raw_input(hwnd, true)?;
        let out = Self { hwnd, inner };
        out.refresh_now();
        Ok(out)
    }

    /// Updates opt-in modes and accent color on an active overlay instance.
    pub fn configure(&self, ripple_enabled: bool, spotlight_enabled: bool, accent_rgb: u32) {
        {
            let mut st = self.inner.borrow_mut();
            st.ripple_enabled = ripple_enabled;
            st.spotlight_enabled = spotlight_enabled;
            st.accent_rgb = accent_rgb;
        }
        self.refresh_now();
    }

    fn refresh_now(&self) {
        let mut st = self.inner.borrow_mut();
        render_overlay_state(self.hwnd, &mut st);
    }
}

impl Drop for WindowsCursorOverlay {
    fn drop(&mut self) {
        let _ = register_mouse_raw_input(self.hwnd, false);
        crate::raw_input_coord::clear_overlay_mouse_hwnd();
        if !self.hwnd.0.is_null() {
            // SAFETY: Destroys owned `HWND`; `WM_NCDESTROY` reclaims `GWLP_USERDATA`.
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

fn overlay_class_name() -> PCWSTR {
    w!("DeskrCursorOverlayClass")
}

fn ensure_overlay_class() -> Result<(), PlatformError> {
    OVERLAY_CLASS
        .get_or_init(|| {
            // SAFETY: Queries module handle for `RegisterClassW`.
            let hmod = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
            let wc = WNDCLASSW {
                lpfnWndProc: Some(overlay_wndproc),
                hInstance: HINSTANCE(hmod.0),
                hCursor: crate::win32_raii::load_arrow_cursor(),
                lpszClassName: overlay_class_name(),
                ..Default::default()
            };
            // SAFETY: Registers process-local window class once.
            if unsafe { RegisterClassW(&wc) } == 0 {
                return Err("RegisterClassW(DeskrCursorOverlayClass) failed".into());
            }
            Ok(())
        })
        .clone()
        .map_err(PlatformError::OperationFailed)
}

fn register_mouse_raw_input(hwnd: HWND, enable: bool) -> Result<(), PlatformError> {
    let dev = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x02,
        dwFlags: if enable {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        },
        hwndTarget: if enable { hwnd } else { HWND::default() },
    };
    let cb = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
    // SAFETY: Documented user-mode Raw Input subscription (`0` hooks, `0` injection).
    unsafe { RegisterRawInputDevices(std::slice::from_ref(&dev), cb) }
        .map_err(|e| PlatformError::OperationFailed(format!("RegisterRawInputDevices: {e}")))
}

// SAFETY: UI-thread Win32 window procedure for `WindowsCursorOverlay`.
unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        // SAFETY: Clears `GWLP_USERDATA` and drops `Rc` once.
        let raw = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        let ptr = raw as *const RefCell<OverlayInner>;
        if !ptr.is_null() {
            // SAFETY: `ptr` came from `Rc::into_raw`.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: Default cleanup.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: Reads `GWLP_USERDATA` owned on this UI thread.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<OverlayInner>;
    // SAFETY: Dereferences live `RefCell<OverlayInner>` on UI thread.
    if let Some(cell) = unsafe { ptr.as_ref() } {
        match msg {
            WM_INPUT => {
                handle_raw_mouse(hwnd, HRAWINPUT(lparam.0 as *mut _), &mut cell.borrow_mut());
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == RIPPLE_TIMER_ID => {
                render_overlay_state(hwnd, &mut cell.borrow_mut());
                return LRESULT(0);
            }
            _ => {}
        }
    }
    // SAFETY: Forwards unhandled messages to `DefWindowProcW`.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn handle_raw_mouse(hwnd: HWND, hraw: HRAWINPUT, st: &mut OverlayInner) {
    if crate::raw_input_coord::is_user_idle_wakeup_armed() {
        crate::raw_input_coord::trigger_user_activity_resumed();
    }
    let mut raw = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let hdr_sz = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    // SAFETY: Reads `RAWINPUT` struct into stack `raw`.
    let copied = unsafe {
        GetRawInputData(
            hraw,
            RID_INPUT,
            Some((&raw mut raw).cast()),
            &raw mut size,
            hdr_sz,
        )
    };
    if copied == u32::MAX || raw.header.dwType != RIM_TYPEMOUSE.0 {
        return;
    }
    // SAFETY: `dwType == RIM_TYPEMOUSE` guarantees `raw.data.mouse` union variant is active.
    let flags = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags };
    let clicked = (flags & (RI_MOUSE_LEFT_DOWN | RI_MOUSE_RIGHT_DOWN)) != 0;
    if clicked && st.ripple_enabled {
        st.ripple_started = Some(Instant::now());
        if !st.timer_armed {
            // SAFETY: Arms 16ms frame timer strictly for the 180ms ripple duration.
            let _ = unsafe { SetTimer(Some(hwnd), RIPPLE_TIMER_ID, 16, None) };
            st.timer_armed = true;
        }
    }
    if st.spotlight_enabled || st.ripple_started.is_some() {
        render_overlay_state(hwnd, st);
    }
}

fn render_overlay_state(hwnd: HWND, st: &mut OverlayInner) {
    let ripple_t = st.ripple_started.and_then(|t0| {
        let p = (t0.elapsed().as_secs_f32() * 1000.0) / RIPPLE_DURATION_MS;
        (p < 1.0).then_some(p.clamp(0.0, 1.0))
    });
    if ripple_t.is_none() {
        st.ripple_started = None;
        if st.timer_armed {
            // SAFETY: Disarms ripple timer immediately when 180ms animation ends (`0` idle wakeups!).
            let _ = unsafe { KillTimer(Some(hwnd), RIPPLE_TIMER_ID) };
            st.timer_armed = false;
        }
    }
    if !st.spotlight_enabled && ripple_t.is_none() {
        // SAFETY: Hides window when idle with spotlight disabled.
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        return;
    }
    let mut pt = POINT::default();
    // SAFETY: Queries physical screen cursor position.
    if unsafe { GetCursorPos(&raw mut pt) }.is_err() {
        return;
    }
    paint_halo_and_ripple(
        &mut st.pixels,
        st.accent_rgb,
        st.spotlight_enabled,
        ripple_t,
    );
    let half = OVERLAY_EDGE_PX / 2;
    let _ = st
        .dib
        .present_premul_rgba(hwnd.0 as isize, pt.x - half, pt.y - half, &st.pixels, None);
    // SAFETY: Shows overlay without activating or stealing focus.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
}

fn paint_halo_and_ripple(rgba: &mut [u8], accent_rgb: u32, spotlight: bool, ripple_t: Option<f32>) {
    rgba.fill(0);
    let r_c = ((accent_rgb >> 16) & 0xFF) as f32;
    let g_c = ((accent_rgb >> 8) & 0xFF) as f32;
    let b_c = (accent_rgb & 0xFF) as f32;
    let center = (OVERLAY_EDGE_PX as f32) * 0.5;
    let ease = ripple_t.map(|t| 1.0 - (1.0 - t) * (1.0 - t));

    for py in 0..OVERLAY_EDGE_PX {
        for px in 0..OVERLAY_EDGE_PX {
            let dx = (px as f32) + 0.5 - center;
            let dy = (py as f32) + 0.5 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let mut alpha = 0.0_f32;
            if spotlight && dist < 38.0 {
                let falloff = 1.0 - (dist / 38.0);
                alpha = alpha.max(falloff * falloff * 0.24);
            }
            if let (Some(t), Some(e)) = (ripple_t, ease) {
                let ring_r = 8.0 + e * 34.0;
                let band = (1.0 - ((dist - ring_r).abs() / 3.0)).clamp(0.0, 1.0);
                alpha = alpha.max(band * (1.0 - t) * 0.72);
            }
            if alpha > 1.0 / 255.0 {
                let idx = ((py * OVERLAY_EDGE_PX + px) * 4) as usize;
                let a_u8 = (alpha * 255.0).round().clamp(1.0, 255.0) as u8;
                rgba[idx] = (r_c * alpha).round() as u8;
                rgba[idx + 1] = (g_c * alpha).round() as u8;
                rgba[idx + 2] = (b_c * alpha).round() as u8;
                rgba[idx + 3] = a_u8;
            }
        }
    }
}
