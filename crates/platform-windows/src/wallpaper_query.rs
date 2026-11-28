//! Non-mutating OS desktop wallpaper query via `IDesktopWallpaper` with `SPI_GETDESKWALLPAPER` fallback.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use deskr_core::RectI32;
use deskr_platform::{MonitorWallpaperInfo, PlatformError, WallpaperPosition, WallpaperQuery};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{COLOR_DESKTOP, GetSysColor};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
    DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper,
};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};
use windows::core::{PCWSTR, PWSTR};

use crate::monitor_topology;
use crate::win32_raii::CoTaskMemGuard;

/// Non-mutating OS wallpaper reader backed by `IDesktopWallpaper` COM + `SystemParametersInfoW`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsWallpaperQuery;

struct StaComGuard {
    should_uninit: bool,
}

impl StaComGuard {
    fn ensure_sta() -> Self {
        // SAFETY: Initializes COM STA when the calling thread has no active COM apartment.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for StaComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Balances the successful `CoInitializeEx` call on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

impl WallpaperQuery for WindowsWallpaperQuery {
    fn query_monitor_wallpapers(&self) -> Result<Vec<MonitorWallpaperInfo>, PlatformError> {
        let _com = StaComGuard::ensure_sta();
        if let Ok(entries) = query_via_idesktop_wallpaper()
            && !entries.is_empty()
        {
            return Ok(entries);
        }
        query_via_spi_fallback()
    }
}

fn query_via_idesktop_wallpaper() -> Result<Vec<MonitorWallpaperInfo>, PlatformError> {
    // SAFETY: `DesktopWallpaper` is the documented shell COM class on Windows 8+.
    let wp: IDesktopWallpaper = unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
        .map_err(|e| PlatformError::OperationFailed(format!("IDesktopWallpaper init: {e}")))?;

    // SAFETY: `GetPosition` queries the OS wallpaper fit mode without modifying OS state.
    let position = unsafe { wp.GetPosition() }
        .map(map_dw_position)
        .unwrap_or(WallpaperPosition::Fill);
    // SAFETY: `GetBackgroundColor` queries the desktop solid background `COLORREF`.
    let bg_color_rgb = unsafe { wp.GetBackgroundColor() }
        .map(|c| colorref_to_rgb_u32(c.0))
        .unwrap_or_else(|_| sys_desktop_bg_rgb());

    // SAFETY: `GetMonitorDevicePathCount` returns active display device paths known to Shell.
    let count = unsafe { wp.GetMonitorDevicePathCount() }
        .map_err(|e| PlatformError::OperationFailed(format!("GetMonitorDevicePathCount: {e}")))?;
    let global_path = read_wallpaper_for_id(&wp, PCWSTR::null()).or_else(spi_wallpaper_path);
    let mut out = Vec::with_capacity(count as usize);

    for idx in 0..count {
        if let Some(info) = read_monitor_entry(&wp, idx, position, bg_color_rgb, &global_path) {
            out.push(info);
        }
    }
    Ok(out)
}

fn read_monitor_entry(
    wp: &IDesktopWallpaper,
    idx: u32,
    position: WallpaperPosition,
    bg_color_rgb: u32,
    global_path: &Option<PathBuf>,
) -> Option<MonitorWallpaperInfo> {
    // SAFETY: `GetMonitorDevicePathAt` returns a `CoTaskMemAlloc`-allocated UTF-16 string.
    let dev_pwstr = unsafe { wp.GetMonitorDevicePathAt(idx) }.ok()?;
    let dev_guard = CoTaskMemGuard(dev_pwstr);
    let monitor_id = pwstr_to_string(dev_guard.0);
    if monitor_id.is_empty() {
        return None;
    }
    // SAFETY: `GetMonitorRECT` fills `RECT` for `dev_guard.0` when monitor is active.
    let rect = unsafe { wp.GetMonitorRECT(PCWSTR(dev_guard.0.0)) }.ok()?;
    let bounds_px = rect_to_i32(rect);
    if bounds_px.width <= 0 || bounds_px.height <= 0 {
        return None;
    }
    let per_mon = read_wallpaper_for_id(wp, PCWSTR(dev_guard.0.0));
    let image_path = per_mon.or_else(|| global_path.clone());
    let (mtime_epoch_secs, file_size_bytes) =
        image_path.as_deref().map(read_file_stamp).unwrap_or((0, 0));
    Some(MonitorWallpaperInfo {
        monitor_id,
        bounds_px,
        image_path,
        mtime_epoch_secs,
        file_size_bytes,
        position,
        bg_color_rgb,
    })
}

fn read_wallpaper_for_id(wp: &IDesktopWallpaper, monitor_id: PCWSTR) -> Option<PathBuf> {
    // SAFETY: `GetWallpaper` returns a `CoTaskMemAlloc`-allocated UTF-16 file path.
    let raw = unsafe { wp.GetWallpaper(monitor_id) }.ok()?;
    let guard = CoTaskMemGuard(raw);
    let path_str = pwstr_to_string(guard.0);
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed);
    path.is_file().then_some(path)
}

fn query_via_spi_fallback() -> Result<Vec<MonitorWallpaperInfo>, PlatformError> {
    let monitors = monitor_topology::enumerate_monitors()?;
    let image_path = spi_wallpaper_path();
    let bg_color_rgb = sys_desktop_bg_rgb();
    let (mtime_epoch_secs, file_size_bytes) =
        image_path.as_deref().map(read_file_stamp).unwrap_or((0, 0));
    Ok(monitors
        .into_iter()
        .map(|m| MonitorWallpaperInfo {
            monitor_id: m.stable_id,
            bounds_px: m.bounds_px,
            image_path: image_path.clone(),
            mtime_epoch_secs,
            file_size_bytes,
            position: WallpaperPosition::Fill,
            bg_color_rgb,
        })
        .collect())
}

pub(crate) fn spi_wallpaper_path() -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    // SAFETY: `buf` is a writable 260-`u16` buffer matching `SPI_GETDESKWALLPAPER`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr().cast()),
            Default::default(),
        )
    };
    if ok.is_err() {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let text = String::from_utf16_lossy(&buf[..end]);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed);
    path.is_file().then_some(path)
}

fn read_file_stamp(path: &Path) -> (u64, u64) {
    let Ok(meta) = fs::metadata(path) else {
        return (0, 0);
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    (mtime, meta.len())
}

fn sys_desktop_bg_rgb() -> u32 {
    // SAFETY: `GetSysColor(COLOR_DESKTOP)` reads a thread-safe system color integer.
    colorref_to_rgb_u32(unsafe { GetSysColor(COLOR_DESKTOP) })
}

const fn colorref_to_rgb_u32(colorref: u32) -> u32 {
    let r = colorref & 0xFF;
    let g = (colorref >> 8) & 0xFF;
    let b = (colorref >> 16) & 0xFF;
    (r << 16) | (g << 8) | b
}

const fn map_dw_position(pos: DESKTOP_WALLPAPER_POSITION) -> WallpaperPosition {
    match pos {
        DWPOS_CENTER => WallpaperPosition::Center,
        DWPOS_TILE => WallpaperPosition::Tile,
        DWPOS_STRETCH => WallpaperPosition::Stretch,
        DWPOS_FIT => WallpaperPosition::Fit,
        DWPOS_SPAN => WallpaperPosition::Span,
        DWPOS_FILL => WallpaperPosition::Fill,
        _ => WallpaperPosition::Fill,
    }
}

const fn rect_to_i32(r: RECT) -> RectI32 {
    RectI32 {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    }
}

fn pwstr_to_string(ptr: PWSTR) -> String {
    if ptr.0.is_null() {
        return String::new();
    }
    // SAFETY: `ptr` is a valid NUL-terminated UTF-16 string allocated by COM until `CoTaskMemGuard` drops.
    unsafe { ptr.to_string() }.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorref_and_position_map_cleanly() {
        assert_eq!(colorref_to_rgb_u32(0x0011_2233), 0x0033_2211);
        assert_eq!(map_dw_position(DWPOS_CENTER), WallpaperPosition::Center);
        assert_eq!(map_dw_position(DWPOS_TILE), WallpaperPosition::Tile);
        assert_eq!(map_dw_position(DWPOS_STRETCH), WallpaperPosition::Stretch);
        assert_eq!(map_dw_position(DWPOS_FIT), WallpaperPosition::Fit);
        assert_eq!(map_dw_position(DWPOS_FILL), WallpaperPosition::Fill);
        assert_eq!(map_dw_position(DWPOS_SPAN), WallpaperPosition::Span);
    }

    #[test]
    fn query_monitor_wallpapers_does_not_fail_or_mutate_os() {
        let q = WindowsWallpaperQuery;
        let res = q.query_monitor_wallpapers();
        assert!(res.is_ok(), "wallpaper query failed: {res:?}");
    }
}
