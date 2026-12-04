//! Click-through behind-icons DirectComposition host window for live video wallpapers.

use std::sync::atomic::{AtomicU64, Ordering};

use deskr_core::RectI32;
use deskr_platform::{DesktopTopology, PlatformError};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISwapChain1};
use windows::Win32::Graphics::Gdi::{
    InvalidateRect, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RedrawWindow, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, GW_HWNDPREV,
    GWLP_HWNDPARENT, GetClassNameW, GetWindow, GetWindowRect, HTTRANSPARENT, HWND_BOTTOM, HWND_TOP,
    IsWindow, MA_NOACTIVATE, RegisterClassExW, SMTO_NORMAL, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SendMessageTimeoutW, SetParent, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, UnregisterClassW, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT,
    WM_SETCURSOR, WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::desktop_hierarchy::detect_desktop_hierarchy;

static LIVE_WIN_COUNTER: AtomicU64 = AtomicU64::new(1);
const WM_SPAWN_WORKERW: u32 = 0x052C;

#[derive(Debug, Clone, Copy)]
struct LiveHostPlacement {
    parent_hwnd: Option<HWND>,
    insert_after: HWND,
    is_child: bool,
}

/// Click-through `WS_EX_NOREDIRECTIONBITMAP` live wallpaper surface hosted strictly behind desktop icons.
pub(crate) struct LiveWallpaperWindow {
    hwnd: HWND,
    parent_hwnd: Option<HWND>,
    insert_after: HWND,
    is_child: bool,
    screen_bounds: RectI32,
    class_atom: u16,
    class_w: Vec<u16>,
    hinstance: HINSTANCE,
    dcomp_device: Option<IDCompositionDevice>,
    dcomp_target: Option<IDCompositionTarget>,
    dcomp_visual: Option<IDCompositionVisual>,
}

impl LiveWallpaperWindow {
    /// Creates the click-through live wallpaper surface strictly behind `SHELLDLL_DefView` icons.
    pub(crate) fn create(desktop_root_hwnd: isize, bounds: RectI32) -> Result<Self, PlatformError> {
        let (class_w, hinstance, atom) = register_live_window_class()?;
        let placement = resolve_live_host_placement(desktop_root_hwnd);
        let (local_x, local_y) = to_local_origin(placement.parent_hwnd, bounds);

        let (style, ex_style, parent_arg) = if placement.is_child {
            (
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_DISABLED,
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                placement.parent_hwnd,
            )
        } else {
            (
                WS_POPUP | WS_DISABLED,
                WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                None,
            )
        };

        // SAFETY: Creates non-activating click-through desktop wallpaper surface window.
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style, PCWSTR(class_w.as_ptr()), w!("deskr-live-wallpaper"), style,
                local_x, local_y, bounds.width.max(1), bounds.height.max(1),
                parent_arg, None, Some(hinstance), None,
            )
        }
        .map_err(|e| {
            // SAFETY: Unregisters unique class if window creation failed.
            let _ = unsafe { UnregisterClassW(PCWSTR(class_w.as_ptr()), Some(hinstance)) };
            PlatformError::OperationFailed(format!("CreateWindowExW(LiveWallpaper): {e}"))
        })?;

        // SAFETY: Places live wallpaper strictly behind `SHELLDLL_DefView` (or at `HWND_BOTTOM` in fallback).
        let _ = unsafe {
            SetWindowPos(
                hwnd, Some(placement.insert_after),
                local_x, local_y, bounds.width.max(1), bounds.height.max(1),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
        Ok(Self {
            hwnd,
            parent_hwnd: placement.parent_hwnd,
            insert_after: placement.insert_after,
            is_child: placement.is_child,
            screen_bounds: bounds,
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

    pub(crate) fn reposition_px(&mut self, bounds: RectI32) {
        self.screen_bounds = bounds;
        let (local_x, local_y) = to_local_origin(self.parent_hwnd, bounds);
        // SAFETY: Repositions owned live wallpaper window on its creating thread behind desktop icons.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd, Some(self.insert_after),
                local_x, local_y, bounds.width.max(1), bounds.height.max(1),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
    }

    pub(crate) fn reattach(&mut self, desktop_root_hwnd: isize) {
        let placement = resolve_live_host_placement(desktop_root_hwnd);
        self.parent_hwnd = placement.parent_hwnd;
        self.insert_after = placement.insert_after;
        if placement.is_child {
            self.is_child = true;
            if let Some(parent) = placement.parent_hwnd {
                // SAFETY: Re-parents live wallpaper child under live `Progman` or behind-icons `WorkerW`.
                let _ = unsafe { SetParent(self.hwnd, Some(parent)) };
            }
        } else {
            self.is_child = false;
            // SAFETY: Updates owner for fallback popup window.
            unsafe { SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, desktop_root_hwnd); }
        }
        let bounds = self.screen_bounds;
        self.reposition_px(bounds);
    }

    /// Re-asserts Z-order strictly behind `SHELLDLL_DefView` (and strictly above native `WorkerW`).
    pub(crate) fn pin_behind_icons(&self) {
        if self.hwnd.0.is_null() {
            return;
        }
        // SAFETY: Called on the worker thread owning `self.hwnd`; keeps surface strictly behind icons.
        let _ = unsafe {
            SetWindowPos(self.hwnd, Some(self.insert_after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
        };
    }

    /// Re-pins above `WorkerW` if Explorer's asynchronous wallpaper crossfade slid a `WorkerW` above us.
    pub(crate) fn ensure_above_workerw(&self) {
        if !self.is_child || self.hwnd.0.is_null() || self.insert_after == HWND_TOP || self.insert_after == HWND_BOTTOM {
            return;
        }
        let mut cur = self.hwnd;
        for _ in 0..6 {
            // SAFETY: Walks preceding siblings inside `Progman` to detect newly spawned crossfade `WorkerW`.
            let Ok(prev) = (unsafe { GetWindow(cur, GW_HWNDPREV) }) else {
                break;
            };
            if prev.0.is_null() || prev == self.insert_after {
                break;
            }
            if is_workerw_class(prev) {
                self.pin_behind_icons();
                return;
            }
            cur = prev;
        }
    }
}

fn is_workerw_class(hwnd: HWND) -> bool {
    const TARGET: [u16; 7] = [b'W' as u16, b'o' as u16, b'r' as u16, b'k' as u16, b'e' as u16, b'r' as u16, b'W' as u16];
    let mut buf = [0u16; 16];
    // SAFETY: Stack UTF-16 buffer for zero-allocation class name check.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    len == TARGET.len() as i32 && buf[..TARGET.len()] == TARGET
}

impl Drop for LiveWallpaperWindow {
    fn drop(&mut self) {
        self.dcomp_visual = None;
        self.dcomp_target = None;
        self.dcomp_device = None;
        let parent_to_repaint = self.parent_hwnd;
        if !self.hwnd.0.is_null() {
            // SAFETY: Hides, detaches from shell parent, and destroys owned live wallpaper HWND cleanly.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                if self.is_child {
                    let _ = SetParent(self.hwnd, None);
                }
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
        if self.class_atom != 0 {
            // SAFETY: Unregisters unique class after destroying its sole window.
            let _ = unsafe { UnregisterClassW(PCWSTR(self.class_w.as_ptr()), Some(self.hinstance)) };
            self.class_atom = 0;
        }
        if let Some(parent) = parent_to_repaint
            && !parent.0.is_null()
            // SAFETY: Checks parent shell handle validity before scheduling asynchronous repaint.
            && unsafe { IsWindow(Some(parent)).as_bool() }
        {
            // SAFETY: Asynchronously invalidates `Progman`/`WorkerW` so static wallpaper reappears immediately.
            unsafe {
                let _ = InvalidateRect(Some(parent), None, true);
                let _ = RedrawWindow(Some(parent), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
            }
        }
    }
}

fn resolve_live_host_placement(desktop_root_hwnd: isize) -> LiveHostPlacement {
    let fallback = LiveHostPlacement { parent_hwnd: None, insert_after: HWND_BOTTOM, is_child: false };
    if desktop_root_hwnd == 0 {
        return fallback;
    }
    let Ok(info) = detect_desktop_hierarchy() else {
        return fallback;
    };
    let progman = HWND(info.progman_hwnd as *mut _);
    // Win11 24H2+: Progman hosts SHELLDLL_DefView (child 0) and WorkerW (child 1).
    if info.topology == DesktopTopology::Win11RaisedProgman && let Some(defview_raw) = info.defview_hwnd {
        return LiveHostPlacement { parent_hwnd: Some(progman), insert_after: HWND(defview_raw as *mut _), is_child: true };
    }
    // Win10 / Win11 <=23H2: spawn split WorkerW via 0x052C and host inside behind-icons WorkerW.
    if let Some(bg_workerw) = spawn_and_find_split_workerw(progman) {
        return LiveHostPlacement { parent_hwnd: Some(bg_workerw), insert_after: HWND_TOP, is_child: true };
    }
    if let Some(defview_raw) = info.defview_hwnd {
        return LiveHostPlacement { parent_hwnd: Some(progman), insert_after: HWND(defview_raw as *mut _), is_child: true };
    }
    fallback
}

fn spawn_and_find_split_workerw(progman: HWND) -> Option<HWND> {
    if progman.0.is_null() {
        return None;
    }
    let mut result = 0usize;
    // SAFETY: Standard Shell desktop split message (`0x052C`) with bounded 500ms timeout.
    let _ = unsafe {
        SendMessageTimeoutW(progman, WM_SPAWN_WORKERW, WPARAM(0xD), LPARAM(0x1), SMTO_NORMAL, 500, Some(&raw mut result))
    };
    let mut found = HWND::default();
    let ptr = (&raw mut found) as isize;
    // SAFETY: Synchronous `EnumWindows` locates the `WorkerW` sibling immediately behind `SHELLDLL_DefView`.
    let _ = unsafe { EnumWindows(Some(find_behind_icons_workerw_proc), LPARAM(ptr)) };
    (!found.0.is_null()).then_some(found)
}

// SAFETY: Synchronous `EnumWindows` callback locating the top-level `WorkerW` sibling right after `SHELLDLL_DefView`.
unsafe extern "system" fn find_behind_icons_workerw_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: Checks whether `hwnd` hosts `SHELLDLL_DefView`.
    let defview = unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
        .ok()
        .filter(|h| !h.0.is_null());
    if defview.is_some() {
        // SAFETY: Queries next top-level `WorkerW` immediately behind `hwnd`.
        let next_worker = unsafe { FindWindowExW(None, Some(hwnd), w!("WorkerW"), PCWSTR::null()) };
        if let Ok(workerw) = next_worker && !workerw.0.is_null() {
            // SAFETY: `lparam` points to caller's stack `HWND`.
            unsafe { *(lparam.0 as *mut HWND) = workerw };
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn to_local_origin(parent_hwnd: Option<HWND>, screen_bounds: RectI32) -> (i32, i32) {
    let Some(parent) = parent_hwnd else {
        return (screen_bounds.x, screen_bounds.y);
    };
    let mut pr = RECT::default();
    // SAFETY: Reads parent desktop window screen bounds to translate virtual-screen pixels to child coords.
    if unsafe { GetWindowRect(parent, &raw mut pr) }.is_ok() {
        (screen_bounds.x - pr.left, screen_bounds.y - pr.top)
    } else {
        (screen_bounds.x, screen_bounds.y)
    }
}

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

// SAFETY: Standard Win32 window procedure for the click-through behind-icons live wallpaper HWND.
unsafe extern "system" fn live_wallpaper_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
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
        // SAFETY: Delegates remaining messages to Win32 default procedure.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
