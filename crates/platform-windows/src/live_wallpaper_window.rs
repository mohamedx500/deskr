//! Click-through desktop-layer DirectComposition host window for live video wallpapers.

use std::sync::atomic::{AtomicU64, Ordering};

use deskr_core::RectI32;
use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISwapChain1};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_HWNDPARENT, HWND_BOTTOM, MA_NOACTIVATE,
    RegisterClassExW, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetWindowLongPtrW, SetWindowPos, UnregisterClassW, WINDOWPOS, WM_ERASEBKGND, WM_MOUSEACTIVATE,
    WM_PAINT, WM_SETCURSOR, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

static LIVE_WIN_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Click-through `WS_EX_NOREDIRECTIONBITMAP` window pinned below Backdrop, Overlay, Widgets, and Boxes.
pub(crate) struct LiveWallpaperWindow {
    hwnd: HWND,
    class_atom: u16,
    class_w: Vec<u16>,
    hinstance: HINSTANCE,
    dcomp_device: Option<IDCompositionDevice>,
    dcomp_target: Option<IDCompositionTarget>,
    dcomp_visual: Option<IDCompositionVisual>,
}

impl LiveWallpaperWindow {
    /// Creates the click-through live wallpaper desktop-layer surface window.
    pub(crate) fn create(desktop_root_hwnd: isize, bounds: RectI32) -> Result<Self, PlatformError> {
        let (class_w, hinstance, atom) = register_live_window_class()?;
        let ex_style = WS_EX_TRANSPARENT
            | WS_EX_NOACTIVATE
            | WS_EX_TOOLWINDOW
            | WS_EX_NOREDIRECTIONBITMAP;
        let owner = (desktop_root_hwnd != 0).then_some(HWND(desktop_root_hwnd as *mut _));
        // SAFETY: Creates non-activating click-through desktop-layer popup window.
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                PCWSTR(class_w.as_ptr()),
                w!("deskr-live-wallpaper"),
                WS_POPUP,
                bounds.x,
                bounds.y,
                bounds.width.max(1),
                bounds.height.max(1),
                owner,
                None,
                Some(hinstance),
                None,
            )
        }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateWindowExW(LiveWallpaper): {e}")))?;

        // SAFETY: Pins immediately to `HWND_BOTTOM` without activating.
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
            dcomp_device: None,
            dcomp_target: None,
            dcomp_visual: None,
        })
    }

    pub(crate) fn raw_hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Binds `swap_chain` onto this window's DirectComposition visual tree and commits.
    pub(crate) fn bind_swap_chain(
        &mut self,
        dxgi_device: &IDXGIDevice,
        swap_chain: &IDXGISwapChain1,
    ) -> Result<(), PlatformError> {
        // SAFETY: Creates DirectComposition device bound to active DXGI device.
        let dev: IDCompositionDevice = unsafe { DCompositionCreateDevice(dxgi_device) }
            .map_err(|e| PlatformError::OperationFailed(format!("DCompositionCreateDevice: {e}")))?;
        // SAFETY: Creates desktop composition target for our owned `self.hwnd`.
        let target = unsafe { dev.CreateTargetForHwnd(self.hwnd, false) }
            .map_err(|e| PlatformError::OperationFailed(format!("CreateTargetForHwnd: {e}")))?;
        // SAFETY: Creates root visual and attaches the DXGI swapchain content.
        let visual = unsafe { dev.CreateVisual() }
            .map_err(|e| PlatformError::OperationFailed(format!("CreateVisual: {e}")))?;
        // SAFETY: `swap_chain` is a live flip-model composition swapchain.
        unsafe { visual.SetContent(swap_chain) }
            .map_err(|e| PlatformError::OperationFailed(format!("Visual::SetContent: {e}")))?;
        // SAFETY: Attaches `visual` as root of `target` and commits synchronously.
        unsafe {
            target.SetRoot(&visual).map_err(|e| {
                PlatformError::OperationFailed(format!("Target::SetRoot: {e}"))
            })?;
            dev.Commit()
                .map_err(|e| PlatformError::OperationFailed(format!("DComp::Commit: {e}")))?;
        }
        self.dcomp_device = Some(dev);
        self.dcomp_target = Some(target);
        self.dcomp_visual = Some(visual);
        Ok(())
    }

    pub(crate) fn reposition_px(&self, bounds: RectI32) {
        // SAFETY: Repositions owned live wallpaper window asynchronously at `HWND_BOTTOM`.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_BOTTOM),
                bounds.x,
                bounds.y,
                bounds.width.max(1),
                bounds.height.max(1),
                SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            )
        };
    }

    pub(crate) fn reattach(&self, desktop_root_hwnd: isize) {
        // SAFETY: Updates owner desktop root and re-pins to `HWND_BOTTOM`.
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, desktop_root_hwnd);
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
            );
        }
    }

    pub(crate) fn pin_bottom(&self) {
        pin_hwnd_bottom(self.hwnd);
    }
}

pub(crate) fn pin_hwnd_bottom(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    // SAFETY: Non-blocking `HWND_BOTTOM` pin keeps live wallpaper strictly below all Deskr surfaces.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        )
    };
}

impl Drop for LiveWallpaperWindow {
    fn drop(&mut self) {
        self.dcomp_visual = None;
        self.dcomp_target = None;
        self.dcomp_device = None;
        if !self.hwnd.0.is_null() {
            // SAFETY: Destroys owned live wallpaper window on drop.
            let _ = unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = HWND::default();
        }
        if self.class_atom != 0 {
            // SAFETY: Unregisters unique class after destroying its sole window.
            let _ = unsafe { UnregisterClassW(PCWSTR(self.class_w.as_ptr()), Some(self.hinstance)) };
            self.class_atom = 0;
        }
    }
}

// SAFETY: Win32 window procedure enforcing zero activation and strict `HWND_BOTTOM` Z-order.
fn register_live_window_class() -> Result<(Vec<u16>, HINSTANCE, u16), PlatformError> {
    let name = format!(
        "DeskrLiveWallpaper_{}_{}",
        std::process::id(),
        LIVE_WIN_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let class_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: Queries current module `HINSTANCE` for window class registration.
    let hmod = unsafe { GetModuleHandleW(None) }
        .map_err(|e| PlatformError::OperationFailed(format!("GetModuleHandleW: {e}")))?;
    let hinstance = HINSTANCE(hmod.0);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(live_wallpaper_wndproc),
        hInstance: hinstance,
        hCursor: crate::win32_raii::load_arrow_cursor(),
        lpszClassName: PCWSTR(class_w.as_ptr()),
        ..Default::default()
    };
    // SAFETY: `wc` holds valid static `live_wallpaper_wndproc` and NUL-terminated class name.
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        return Err(PlatformError::OperationFailed(
            "RegisterClassExW(LiveWallpaper) failed".into(),
        ));
    }
    Ok((class_w, hinstance, atom))
}

// SAFETY: Standard Win32 window procedure for the click-through live wallpaper surface HWND.
unsafe extern "system" fn live_wallpaper_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            // SAFETY: DirectComposition presents the swapchain; validate paint region cleanly.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if let Some(res) = crate::win32_raii::handle_client_setcursor(lparam) {
                return res;
            }
            // SAFETY: Delegates non-client `WM_SETCURSOR` to Win32 default procedure.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_WINDOWPOSCHANGING if lparam.0 != 0 => {
            // SAFETY: `lparam` points to `WINDOWPOS` during `WM_WINDOWPOSCHANGING`.
            let wp = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            wp.hwndInsertAfter = HWND_BOTTOM;
            LRESULT(0)
        }
        // SAFETY: Delegates remaining messages to Win32 default procedure.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
