//! Zero-polling OS probes for fullscreen apps/games, covered desktop, battery saver, and user idle.

use deskr_core::RectI32;
use deskr_platform::WallpaperPauseProbe;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    IsIconic, IsWindowVisible, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT,
};
use windows::core::BOOL;

use crate::desktop_surface::is_window_cloaked;
use crate::monitor_topology;

/// Samples fullscreen, covered-desktop, battery-saver, and user-idle conditions without polling loops.
#[must_use]
pub fn probe_windows_pause_state() -> WallpaperPauseProbe {
    WallpaperPauseProbe {
        fullscreen_active: is_fullscreen_active(),
        desktop_covered: is_primary_desktop_covered(),
        battery_saver_active: is_battery_saver_active(),
        screen_off: false,
        user_idle_secs: sample_user_idle_secs(),
    }
}

fn is_battery_saver_active() -> bool {
    let mut st = SYSTEM_POWER_STATUS::default();
    // SAFETY: `GetSystemPowerStatus` writes battery/saver flags into stack `st`.
    if unsafe { GetSystemPowerStatus(&raw mut st) }.is_err() {
        return false;
    }
    st.SystemStatusFlag != 0
}

fn sample_user_idle_secs() -> u64 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info.cbSize` is initialized to `sizeof(LASTINPUTINFO)`.
    if !unsafe { GetLastInputInfo(&raw mut info) }.as_bool() {
        return 0;
    }
    // SAFETY: `GetTickCount` has no preconditions; wrapping subtraction handles 49.7-day rollover.
    let now_ticks = unsafe { GetTickCount() };
    u64::from(now_ticks.wrapping_sub(info.dwTime) / 1000)
}

fn is_fullscreen_active() -> bool {
    // SAFETY: `SHQueryUserNotificationState` queries Shell D3D/presentation fullscreen state safely.
    if let Ok(state) = unsafe { SHQueryUserNotificationState() }
        && (state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE)
    {
        return true;
    }
    // SAFETY: `GetForegroundWindow` returns the current foreground `HWND` or null.
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() || is_shell_or_deskr_window(fg) {
        return false;
    }
    // SAFETY: Checks visibility and iconic state on `fg`.
    if unsafe { !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() } {
        return false;
    }
    // SAFETY: Ignore click-through layered overlays (e.g. GPU/HUD overlays) that do not hide desktop.
    let ex = unsafe { GetWindowLongPtrW(fg, GWL_EXSTYLE) } as u32;
    if (ex & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0)) == (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) {
        return false;
    }
    let mut win_rect = RECT::default();
    // SAFETY: Reads `fg` bounds into stack `RECT`.
    if unsafe { GetWindowRect(fg, &raw mut win_rect) }.is_err() {
        return false;
    }
    // SAFETY: Queries the monitor nearest to `fg`.
    let hmon = unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `mi.cbSize` is initialized for `GetMonitorInfoW`.
    if !unsafe { GetMonitorInfoW(hmon, &raw mut mi) }.as_bool() {
        return false;
    }
    let _ = QUNS_BUSY;
    win_rect.left <= mi.rcMonitor.left
        && win_rect.top <= mi.rcMonitor.top
        && win_rect.right >= mi.rcMonitor.right
        && win_rect.bottom >= mi.rcMonitor.bottom
}

struct CoverageSearch {
    work_area: RectI32,
    covered_cells: [u64; 4], // 16x16 coarse grid = 256 cells across primary work area
}

fn is_primary_desktop_covered() -> bool {
    let Ok(monitors) = monitor_topology::enumerate_monitors() else {
        return false;
    };
    let Some(primary) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
        return false;
    };
    let wa = primary.work_area_px;
    if wa.width <= 0 || wa.height <= 0 {
        return false;
    }
    let mut search = CoverageSearch {
        work_area: wa,
        covered_cells: [0; 4],
    };
    let ptr = (&raw mut search) as isize;
    // SAFETY: `enum_coverage_proc` mutates `search` solely during synchronous `EnumWindows`.
    let _ = unsafe { EnumWindows(Some(enum_coverage_proc), LPARAM(ptr)) };
    let covered: u32 = search.covered_cells.iter().map(|w| w.count_ones()).sum();
    // >= 244 / 256 cells (~95.3%) covered by normal uncloaked app windows.
    covered >= 244
}

// SAFETY: Synchronous `EnumWindows` callback marking 16x16 grid coverage of normal app windows.
unsafe extern "system" fn enum_coverage_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: Skips invisible or minimized windows.
    if unsafe { !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() } {
        return BOOL(1);
    }
    // SAFETY: Reads extended style bits to exclude tool/no-activate and click-through layered overlays.
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    if (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)) != 0
        || (ex & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0))
            == (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0)
    {
        return BOOL(1);
    }
    if is_window_cloaked(hwnd).unwrap_or(false) || is_shell_or_deskr_window(hwnd) {
        return BOOL(1);
    }
    let mut r = RECT::default();
    // SAFETY: Queries window screen rectangle.
    if unsafe { GetWindowRect(hwnd, &raw mut r) }.is_err() {
        return BOOL(1);
    }
    // SAFETY: `lparam` points to `CoverageSearch` on the caller stack.
    let search = unsafe { &mut *(lparam.0 as *mut CoverageSearch) };
    mark_grid_cells(search, r);
    BOOL(1)
}

fn mark_grid_cells(search: &mut CoverageSearch, r: RECT) {
    let wa = search.work_area;
    let ix0 = r.left.max(wa.x);
    let iy0 = r.top.max(wa.y);
    let ix1 = r.right.min(wa.x + wa.width);
    let iy1 = r.bottom.min(wa.y + wa.height);
    if ix1 <= ix0 || iy1 <= iy0 {
        return;
    }
    let gx0 = (((ix0 - wa.x) as i64 * 16) / i64::from(wa.width)).clamp(0, 16) as usize;
    let gx1 = (((ix1 - wa.x) as i64 * 16 + i64::from(wa.width) - 1) / i64::from(wa.width))
        .clamp(0, 16) as usize;
    let gy0 = (((iy0 - wa.y) as i64 * 16) / i64::from(wa.height)).clamp(0, 16) as usize;
    let gy1 = (((iy1 - wa.y) as i64 * 16 + i64::from(wa.height) - 1) / i64::from(wa.height))
        .clamp(0, 16) as usize;
    for gy in gy0..gy1 {
        for gx in gx0..gx1 {
            let bit = gy * 16 + gx;
            search.covered_cells[bit / 64] |= 1u64 << (bit % 64);
        }
    }
}

fn is_shell_or_deskr_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    // SAFETY: `buf` is a writable stack UTF-16 buffer for class name inspection.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return false;
    }
    let cls = String::from_utf16_lossy(&buf[..len as usize]);
    cls.eq_ignore_ascii_case("Progman")
        || cls.eq_ignore_ascii_case("WorkerW")
        || cls.eq_ignore_ascii_case("Shell_TrayWnd")
        || cls.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
        || cls.starts_with("Deskr")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_coverage_rounds_up_1px_inset_and_excludes_secondary_monitor() {
        let mut s = CoverageSearch {
            work_area: RectI32 {
                x: 0,
                y: 0,
                width: 1920,
                height: 1032,
            },
            covered_cells: [0; 4],
        };
        mark_grid_cells(
            &mut s,
            RECT {
                left: 0,
                top: 0,
                right: 1919,
                bottom: 1031,
            },
        );
        let covered: u32 = s.covered_cells.iter().map(|w| w.count_ones()).sum();
        assert!(
            covered >= 244,
            "expected >= 244 covered cells, got {covered}"
        );

        let mut sec = CoverageSearch {
            work_area: s.work_area,
            covered_cells: [0; 4],
        };
        mark_grid_cells(
            &mut sec,
            RECT {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1080,
            },
        );
        assert_eq!(sec.covered_cells, [0; 4]);
    }
}
