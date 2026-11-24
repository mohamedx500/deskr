//! Premultiplied ARGB layered surface rendering and Z-order verification helpers.

use deskr_platform::{PlatformError, SurfacePresentationMode};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, SIZE};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetPixel,
    HBITMAP, HDC, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{IShellDispatch4, Shell};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, IsWindowVisible,
    PW_RENDERFULLCONTENT, ULW_ALPHA, UpdateLayeredWindow, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

/// Observed top-level Z-order placement relative to `Progman` and normal app windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZOrderPlacement {
    /// Zero-based index of the desktop-layer window in top-level Z-order (`None` if not found).
    pub window_index: Option<usize>,
    /// Zero-based index of `Progman` in top-level Z-order (`None` if not found).
    pub progman_index: Option<usize>,
    /// Zero-based index of the lowest visible non-tool app window above `Progman`.
    pub lowest_visible_app_index: Option<usize>,
    /// Total visible top-level windows enumerated.
    pub total_visible_windows: usize,
}

impl ZOrderPlacement {
    /// Returns `true` when the desktop-layer window sits strictly above `Progman`
    /// and below visible normal application windows (if any exist).
    #[must_use]
    pub fn is_desktop_layer_valid(&self) -> bool {
        let (Some(win_idx), Some(prog_idx)) = (self.window_index, self.progman_index) else {
            return false;
        };
        let above_progman = win_idx < prog_idx;
        let below_apps = self
            .lowest_visible_app_index
            .is_none_or(|app_idx| win_idx > app_idx);
        above_progman && below_apps
    }
}

struct LayeredSurfaceDc {
    mem_dc: HDC,
    dib: HBITMAP,
    bits_ptr: *mut std::ffi::c_void,
}

impl LayeredSurfaceDc {
    fn create(width: i32, height: i32) -> Result<Self, PlatformError> {
        let bmi = argb_bitmap_info(width, height)?;
        // SAFETY: `CreateCompatibleDC(None)` creates a memory DC compatible with the screen.
        let mem_dc = unsafe { CreateCompatibleDC(None) };
        if mem_dc.is_invalid() {
            return Err(PlatformError::OperationFailed(
                "CreateCompatibleDC failed".into(),
            ));
        }
        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        // SAFETY: `bmi` is a valid 32bpp DIB header; `bits_ptr` receives the pixel buffer pointer.
        let dib = unsafe {
            CreateDIBSection(
                Some(mem_dc),
                &bmi,
                DIB_RGB_COLORS,
                &raw mut bits_ptr,
                None,
                0,
            )
        }
        .map_err(|e| {
            // SAFETY: `mem_dc` was created above and is released on error.
            let _ = unsafe { DeleteDC(mem_dc) };
            PlatformError::OperationFailed(format!("CreateDIBSection failed: {e}"))
        })?;
        Ok(Self {
            mem_dc,
            dib,
            bits_ptr,
        })
    }
}

impl Drop for LayeredSurfaceDc {
    fn drop(&mut self) {
        // SAFETY: `dib` and `mem_dc` are owned locally and destroyed once here.
        unsafe {
            let _ = DeleteObject(self.dib.into());
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

fn argb_bitmap_info(width: i32, height: i32) -> Result<BITMAPINFO, PlatformError> {
    Ok(BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>())
                .map_err(|e| PlatformError::OperationFailed(format!("header size: {e}")))?,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    })
}

/// Paints a premultiplied ARGB test card into `hwnd` using `UpdateLayeredWindow`.
pub fn paint_layered_argb_surface(
    hwnd: HWND,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<(), PlatformError> {
    if width <= 0 || height <= 0 {
        return Err(PlatformError::OperationFailed(
            "surface width and height must be positive".into(),
        ));
    }
    let surface = LayeredSurfaceDc::create(width, height)?;
    if !surface.bits_ptr.is_null() {
        let len = (width as usize) * (height as usize);
        // SAFETY: `bits_ptr` points to `width * height` `u32` pixels allocated by `CreateDIBSection`.
        let pixels = unsafe { std::slice::from_raw_parts_mut(surface.bits_ptr.cast::<u32>(), len) };
        fill_premultiplied_argb(pixels, width as usize, height as usize);
    }
    commit_layered_bitmap(hwnd, surface.mem_dc, surface.dib, x, y, width, height)
}

fn commit_layered_bitmap(
    hwnd: HWND,
    mem_dc: windows::Win32::Graphics::Gdi::HDC,
    dib: HBITMAP,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<(), PlatformError> {
    // SAFETY: `mem_dc` and `dib` are valid GDI handles; `old` is restored before return.
    let old = unsafe { SelectObject(mem_dc, dib.into()) };
    let pt_dst = POINT { x, y };
    let size = SIZE {
        cx: width,
        cy: height,
    };
    let pt_src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: u8::try_from(AC_SRC_OVER).unwrap_or(0),
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: u8::try_from(AC_SRC_ALPHA).unwrap_or(1),
    };
    // SAFETY: `hwnd`, `mem_dc`, point/size structs, and `blend` are all valid for `ULW_ALPHA`.
    let res = unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            Some(&pt_dst),
            Some(&size),
            Some(mem_dc),
            Some(&pt_src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    };
    // SAFETY: Restores the previous GDI object into `mem_dc`.
    let _ = unsafe { SelectObject(mem_dc, old) };
    res.map_err(|e| PlatformError::OperationFailed(format!("UpdateLayeredWindow failed: {e}")))
}

fn fill_premultiplied_argb(pixels: &mut [u32], width: usize, height: usize) {
    for py in 0..height {
        for px in 0..width {
            let is_border = px == 0 || py == 0 || px + 1 == width || py + 1 == height;
            let (a, r, g, b): (u32, u32, u32, u32) = if is_border {
                (220, 0, 120, 212)
            } else if py < 32 {
                (205, 28, 32, 38)
            } else {
                (170, 20, 24, 29)
            };
            let pr = (r * a) / 255;
            let pg = (g * a) / 255;
            let pb = (b * a) / 255;
            pixels[py * width + px] = (a << 24) | (pr << 16) | (pg << 8) | pb;
        }
    }
}

/// Checks whether DWM currently cloaks `hwnd` (e.g., on another virtual desktop).
pub fn is_window_cloaked(hwnd: HWND) -> Result<bool, PlatformError> {
    let mut cloaked = 0u32;
    let size = u32::try_from(std::mem::size_of::<u32>())
        .map_err(|e| PlatformError::OperationFailed(format!("size_of overflow: {e}")))?;
    // SAFETY: `cloaked` is a valid 4-byte output buffer for `DWMWA_CLOAKED`.
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size) }
        .map_err(|e| {
            PlatformError::OperationFailed(format!("DwmGetWindowAttribute failed: {e}"))
        })?;
    Ok(cloaked != 0)
}

/// Checks whether a window has the expected taskbar/Alt+Tab exclusion extended styles.
#[must_use]
pub fn has_desktop_layer_ex_styles(hwnd: HWND) -> bool {
    // SAFETY: `GetWindowLongPtrW` safely reads extended window styles for a valid `HWND`.
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let has_tool = (ex & WS_EX_TOOLWINDOW.0) != 0;
    let has_noact = (ex & WS_EX_NOACTIVATE.0) != 0;
    let has_alpha_mode = (ex & (WS_EX_LAYERED.0 | WS_EX_NOREDIRECTIONBITMAP.0)) != 0;
    let no_app = (ex & WS_EX_APPWINDOW.0) == 0;
    has_tool && has_noact && has_alpha_mode && no_app
}

/// Checks extended styles for an explicit [`SurfacePresentationMode`].
#[must_use]
pub fn has_desktop_layer_ex_styles_for(hwnd: HWND, mode: SurfacePresentationMode) -> bool {
    // SAFETY: `GetWindowLongPtrW` safely reads extended window styles for a valid `HWND`.
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let has_tool = (ex & WS_EX_TOOLWINDOW.0) != 0;
    let has_noact = (ex & WS_EX_NOACTIVATE.0) != 0;
    let no_app = (ex & WS_EX_APPWINDOW.0) == 0;
    let mode_ok = match mode {
        SurfacePresentationMode::LayeredBitmap => (ex & WS_EX_LAYERED.0) != 0,
        SurfacePresentationMode::DirectComposition => {
            (ex & WS_EX_NOREDIRECTIONBITMAP.0) != 0 && (ex & WS_EX_LAYERED.0) == 0
        }
    };
    has_tool && has_noact && no_app && mode_ok
}

/// Invokes `IShellDispatch4::ToggleDesktop` (the documented COM equivalent of `Win+D`).
pub fn toggle_desktop_win_d() -> Result<(), PlatformError> {
    // SAFETY: Initializes COM STA on the current thread; balanced by `CoUninitialize` below.
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let should_uninit = hr.is_ok();
    let res = (|| -> Result<(), PlatformError> {
        // SAFETY: `Shell` is the documented shell automation coclass implementing `IShellDispatch4`.
        let dispatch: IShellDispatch4 = unsafe { CoCreateInstance(&Shell, None, CLSCTX_ALL) }
            .map_err(|e| PlatformError::OperationFailed(format!("CoCreateInstance(Shell): {e}")))?;
        // SAFETY: `ToggleDesktop` toggles the desktop show/restore state safely.
        unsafe { dispatch.ToggleDesktop() }
            .map_err(|e| PlatformError::OperationFailed(format!("ToggleDesktop failed: {e}")))
    })();
    if should_uninit {
        // SAFETY: Matches successful `CoInitializeEx` on this thread.
        unsafe { CoUninitialize() };
    }
    res
}

/// Samples a single screen pixel `(r, g, b)` at `(x, y)` on the active thread desktop.
pub fn sample_screen_pixel_rgb(x: i32, y: i32) -> Result<(u8, u8, u8), PlatformError> {
    // SAFETY: `GetDC(None)` acquires the screen DC; released via `ReleaseDC` below.
    let hdc = unsafe { GetDC(None) };
    if hdc.is_invalid() {
        return Err(PlatformError::OperationFailed("GetDC(None) failed".into()));
    }
    // SAFETY: `hdc` is a valid screen DC.
    let raw = unsafe { GetPixel(hdc, x, y) };
    // SAFETY: Balances `GetDC(None)`.
    let _ = unsafe { ReleaseDC(None, hdc) };
    if raw.0 == u32::MAX {
        return Err(PlatformError::OperationFailed(
            "GetPixel returned CLR_INVALID".into(),
        ));
    }
    let r = (raw.0 & 0xFF) as u8;
    let g = ((raw.0 >> 8) & 0xFF) as u8;
    let b = ((raw.0 >> 16) & 0xFF) as u8;
    Ok((r, g, b))
}

/// Captures `(r, g, b, a)` of a window at local `(x, y)` via `PrintWindow(PW_RENDERFULLCONTENT)`.
pub fn capture_window_pixel_rgba(
    raw_hwnd: isize,
    x: i32,
    y: i32,
) -> Result<(u8, u8, u8, u8), PlatformError> {
    let hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
    let (left, top, right, bottom) = window_rect(hwnd)?;
    let width = right - left;
    let height = bottom - top;
    if x < 0 || y < 0 || x >= width || y >= height {
        return Err(PlatformError::OperationFailed("pixel out of bounds".into()));
    }
    let surface = LayeredSurfaceDc::create(width, height)?;
    // SAFETY: `surface.mem_dc` and `surface.dib` are valid GDI handles; `old` is restored below.
    let old = unsafe { SelectObject(surface.mem_dc, surface.dib.into()) };
    // SAFETY: `PrintWindow` with `PW_RENDERFULLCONTENT` renders DWM/DComp content into `mem_dc`.
    let ok = unsafe {
        PrintWindow(
            hwnd,
            surface.mem_dc,
            PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT),
        )
    };
    // SAFETY: Restores previous object in `mem_dc`.
    let _ = unsafe { SelectObject(surface.mem_dc, old) };
    if !ok.as_bool() || surface.bits_ptr.is_null() {
        return Err(PlatformError::OperationFailed("PrintWindow failed".into()));
    }
    let idx = (y as usize) * (width as usize) + (x as usize);
    // SAFETY: `bits_ptr` holds `width * height` `u32` BGRA pixels.
    let px = unsafe { *surface.bits_ptr.cast::<u32>().add(idx) };
    let a = ((px >> 24) & 0xFF) as u8;
    let r = ((px >> 16) & 0xFF) as u8;
    let g = ((px >> 8) & 0xFF) as u8;
    let b = (px & 0xFF) as u8;
    Ok((r, g, b, a))
}

/// Reads the current window bounding rectangle.
pub fn window_rect(hwnd: HWND) -> Result<(i32, i32, i32, i32), PlatformError> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid writable `RECT`.
    unsafe { GetWindowRect(hwnd, &raw mut rect) }
        .map_err(|e| PlatformError::OperationFailed(format!("GetWindowRect failed: {e}")))?;
    Ok((rect.left, rect.top, rect.right, rect.bottom))
}

struct ZOrderSearch {
    target: isize,
    progman: isize,
    visible_idx: usize,
    placement: ZOrderPlacement,
}

/// Inspects live top-level Z-order across `WinSta0\Default` relative to `progman_hwnd`.
pub fn inspect_z_order(target: HWND, progman_hwnd: isize) -> ZOrderPlacement {
    let mut state = ZOrderSearch {
        target: target.0 as isize,
        progman: progman_hwnd,
        visible_idx: 0,
        placement: ZOrderPlacement {
            window_index: None,
            progman_index: None,
            lowest_visible_app_index: None,
            total_visible_windows: 0,
        },
    };
    let ptr = (&raw mut state) as isize;
    // SAFETY: `enum_zorder_proc` accesses `state` solely during synchronous `EnumWindows`.
    let _ = unsafe { EnumWindows(Some(enum_zorder_proc), LPARAM(ptr)) };
    state.placement.total_visible_windows = state.visible_idx;
    state.placement
}

// SAFETY: Called synchronously by `EnumWindows` with `LPARAM` pointing to `ZOrderSearch`.
unsafe extern "system" fn enum_zorder_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `IsWindowVisible` safely checks visibility of an enumerated `HWND`.
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return BOOL(1);
    }
    // SAFETY: `lparam` points to `ZOrderSearch` on the caller stack during synchronous `EnumWindows`.
    let state = unsafe { &mut *(lparam.0 as *mut ZOrderSearch) };
    let raw = hwnd.0 as isize;
    let idx = state.visible_idx;
    state.visible_idx += 1;

    if raw == state.target {
        state.placement.window_index = Some(idx);
    } else if raw == state.progman {
        state.placement.progman_index = Some(idx);
    } else {
        // SAFETY: `GetWindowLongPtrW` reads style bits for normal app window classification.
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        if (ex & WS_EX_TOOLWINDOW.0) == 0 && state.placement.progman_index.is_none() {
            state.placement.lowest_visible_app_index = Some(idx);
        }
    }
    BOOL(1)
}
