//! Desktop shell host placement, WorkerW discovery, and Win32 class/wndproc for live wallpapers.

use std::sync::atomic::{AtomicU64, Ordering};

use deskr_core::RectI32;
use deskr_platform::{DesktopTopology, PlatformError};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, EnumWindows, FindWindowExW, GetClassNameW, GetWindowRect,
    HTTRANSPARENT, HWND_BOTTOM, HWND_TOP, MA_NOACTIVATE, RegisterClassExW, SMTO_NORMAL,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageTimeoutW, SetWindowPos, UnregisterClassW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT,
    WM_SETCURSOR, WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::desktop_hierarchy::detect_desktop_hierarchy;

static LIVE_WIN_COUNTER: AtomicU64 = AtomicU64::new(1);
const WM_SPAWN_WORKERW: u32 = 0x052C;

#[derive(Debug, Clone, Copy)]
pub(crate) struct LiveHostPlacement {
    pub(crate) parent_hwnd: Option<HWND>,
    pub(crate) insert_after: HWND,
    pub(crate) is_child: bool,
}

fn live_window_styles(
    placement: LiveHostPlacement,
) -> (WINDOW_STYLE, WINDOW_EX_STYLE, Option<HWND>) {
    if placement.is_child {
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
    }
}

pub(crate) fn create_live_hwnd(
    class_w: &[u16],
    hinstance: HINSTANCE,
    placement: LiveHostPlacement,
    local_origin: (i32, i32),
    bounds: RectI32,
) -> Result<HWND, PlatformError> {
    let (style, ex_style, parent_arg) = live_window_styles(placement);
    let (local_x, local_y) = local_origin;
    // SAFETY: Creates non-activating click-through desktop wallpaper surface window.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_w.as_ptr()),
            w!("deskr-live-wallpaper"),
            style,
            local_x,
            local_y,
            bounds.width.max(1),
            bounds.height.max(1),
            parent_arg,
            None,
            Some(hinstance),
            None,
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
            hwnd,
            Some(placement.insert_after),
            local_x,
            local_y,
            bounds.width.max(1),
            bounds.height.max(1),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    };
    Ok(hwnd)
}

pub(crate) fn is_workerw_class(hwnd: HWND) -> bool {
    const TARGET: [u16; 7] = [
        b'W' as u16,
        b'o' as u16,
        b'r' as u16,
        b'k' as u16,
        b'e' as u16,
        b'r' as u16,
        b'W' as u16,
    ];
    let mut buf = [0u16; 16];
    // SAFETY: Stack UTF-16 buffer for zero-allocation class name check.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    len == TARGET.len() as i32 && buf[..TARGET.len()] == TARGET
}

pub(crate) fn resolve_live_host_placement(desktop_root_hwnd: isize) -> LiveHostPlacement {
    let fallback = LiveHostPlacement {
        parent_hwnd: None,
        insert_after: HWND_BOTTOM,
        is_child: false,
    };
    if desktop_root_hwnd == 0 {
        return fallback;
    }
    let Ok(info) = detect_desktop_hierarchy() else {
        return fallback;
    };
    let progman = HWND(info.progman_hwnd as *mut _);
    // Win11 24H2+: Progman hosts SHELLDLL_DefView (child 0) and WorkerW (child 1).
    if info.topology == DesktopTopology::Win11RaisedProgman
        && let Some(defview_raw) = info.defview_hwnd
    {
        return LiveHostPlacement {
            parent_hwnd: Some(progman),
            insert_after: HWND(defview_raw as *mut _),
            is_child: true,
        };
    }
    // Win10 / Win11 <=23H2: spawn split WorkerW via 0x052C and host inside behind-icons WorkerW.
    if let Some(bg_workerw) = spawn_and_find_split_workerw(progman) {
        return LiveHostPlacement {
            parent_hwnd: Some(bg_workerw),
            insert_after: HWND_TOP,
            is_child: true,
        };
    }
    if let Some(defview_raw) = info.defview_hwnd {
        return LiveHostPlacement {
            parent_hwnd: Some(progman),
            insert_after: HWND(defview_raw as *mut _),
            is_child: true,
        };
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
        SendMessageTimeoutW(
            progman,
            WM_SPAWN_WORKERW,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL,
            500,
            Some(&raw mut result),
        )
    };
    let mut found = HWND::default();
    let ptr = (&raw mut found) as isize;
    // SAFETY: Synchronous `EnumWindows` locates the `WorkerW` sibling immediately behind `SHELLDLL_DefView`.
    let _ = unsafe { EnumWindows(Some(find_behind_icons_workerw_proc), LPARAM(ptr)) };
    (!found.0.is_null()).then_some(found)
}

// SAFETY: Synchronous `EnumWindows` callback locating the top-level `WorkerW` sibling right after `SHELLDLL_DefView`.
unsafe extern "system" fn find_behind_icons_workerw_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let defview =
        // SAFETY: Checks whether `hwnd` hosts `SHELLDLL_DefView`.
        unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
            .ok()
            .filter(|h| !h.0.is_null());
    if defview.is_some() {
        // SAFETY: Queries next top-level `WorkerW` immediately behind `hwnd`.
        let next_worker = unsafe { FindWindowExW(None, Some(hwnd), w!("WorkerW"), PCWSTR::null()) };
        if let Ok(workerw) = next_worker
            && !workerw.0.is_null()
        {
            // SAFETY: `lparam` points to caller's stack `HWND`.
            unsafe { *(lparam.0 as *mut HWND) = workerw };
            return BOOL(0);
        }
    }
    BOOL(1)
}

pub(crate) fn to_local_origin(parent_hwnd: Option<HWND>, screen_bounds: RectI32) -> (i32, i32) {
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

pub(crate) fn register_live_window_class() -> Result<(Vec<u16>, HINSTANCE, u16), PlatformError> {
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
