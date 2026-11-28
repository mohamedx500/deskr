//! Documented Windows `IDesktopWallpaper` COM wallpaper manager and transactional restorer (`M2.2`).

use std::path::Path;

use deskr_core::{LocalWallTime, WallpaperMonitorEntry, WallpaperPosition, WallpaperSnapshot};
use deskr_platform::{
    MonitorWallpaperInfo, PlatformError, WallpaperManager, WallpaperPauseProbe, WallpaperQuery,
};
use windows::Win32::Foundation::COLORREF;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
    DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_SETDESKWALLPAPER, SPIF_SENDWININICHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
};
use windows::core::{HSTRING, PCWSTR};

use crate::wallpaper_pause_probe::probe_windows_pause_state;
use crate::wallpaper_query::{WindowsWallpaperQuery, spi_wallpaper_path};

/// Zero-resident-cost Windows wallpaper manager backed by `IDesktopWallpaper` COM.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsWallpaperManager;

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

impl WallpaperQuery for WindowsWallpaperManager {
    fn query_monitor_wallpapers(&self) -> Result<Vec<MonitorWallpaperInfo>, PlatformError> {
        WindowsWallpaperQuery.query_monitor_wallpapers()
    }
}

impl WallpaperManager for WindowsWallpaperManager {
    fn capture_snapshot(&self) -> Result<WallpaperSnapshot, PlatformError> {
        let entries = self.query_monitor_wallpapers()?;
        let original_position = entries
            .first()
            .map_or(WallpaperPosition::Fill, |e| e.position);
        let original_bg_rgb = entries.first().map_or(0, |e| e.bg_color_rgb);
        let global_image_path = spi_wallpaper_path().map(|p| p.to_string_lossy().into_owned());
        let per_monitor = entries
            .into_iter()
            .map(|e| WallpaperMonitorEntry {
                monitor_id: e.monitor_id,
                image_path: e.image_path.map(|p| p.to_string_lossy().into_owned()),
            })
            .collect();
        Ok(WallpaperSnapshot {
            per_monitor,
            global_image_path,
            original_position,
            original_bg_rgb,
            modified_by_deskr: false,
        })
    }

    fn set_wallpaper(
        &mut self,
        monitor_id: Option<&str>,
        image_path: &Path,
    ) -> Result<(), PlatformError> {
        if !image_path.is_file() {
            return Err(PlatformError::OperationFailed(format!(
                "wallpaper image does not exist: '{}'",
                image_path.display()
            )));
        }
        let _com = StaComGuard::ensure_sta();
        let img_w = HSTRING::from(image_path.as_os_str());
        if let Ok(wp) = create_desktop_wallpaper_com() {
            if let Some(mon) = monitor_id
                && let Some(dev_path) = resolve_device_path_for(&wp, mon)
            {
                let dev_w = HSTRING::from(dev_path);
                // SAFETY: `dev_w` and `img_w` are valid UTF-16 strings for `IDesktopWallpaper::SetWallpaper`.
                return unsafe { wp.SetWallpaper(&dev_w, &img_w) }.map_err(|e| {
                    PlatformError::OperationFailed(format!("IDesktopWallpaper::SetWallpaper: {e}"))
                });
            }
            // SAFETY: `PCWSTR::null()` applies `img_w` across all active monitors.
            if unsafe { wp.SetWallpaper(PCWSTR::null(), &img_w) }.is_ok() {
                return Ok(());
            }
        }
        set_wallpaper_spi_fallback(&img_w)
    }

    fn set_position(&mut self, position: WallpaperPosition) -> Result<(), PlatformError> {
        let _com = StaComGuard::ensure_sta();
        let wp = create_desktop_wallpaper_com()?;
        // SAFETY: `to_dw_position` maps strictly to documented `DWPOS_*` constants.
        unsafe { wp.SetPosition(to_dw_position(position)) }.map_err(|e| {
            PlatformError::OperationFailed(format!("IDesktopWallpaper::SetPosition: {e}"))
        })
    }

    fn set_background_color(&mut self, rgb: u32) -> Result<(), PlatformError> {
        let _com = StaComGuard::ensure_sta();
        let wp = create_desktop_wallpaper_com()?;
        // SAFETY: Sets desktop solid `COLORREF` (`0x00BBGGRR`).
        unsafe { wp.SetBackgroundColor(rgb_u32_to_colorref(rgb)) }.map_err(|e| {
            PlatformError::OperationFailed(format!("IDesktopWallpaper::SetBackgroundColor: {e}"))
        })
    }

    fn restore_snapshot(&mut self, snapshot: &WallpaperSnapshot) -> Result<(), PlatformError> {
        if !snapshot.modified_by_deskr {
            return Ok(());
        }
        let _ = self.set_background_color(snapshot.original_bg_rgb);
        let _ = self.set_position(snapshot.original_position);
        let mut any_applied = false;
        for entry in &snapshot.per_monitor {
            if let Some(ref p) = entry.image_path {
                let path = Path::new(p);
                if path.is_file() && self.set_wallpaper(Some(&entry.monitor_id), path).is_ok() {
                    any_applied = true;
                }
            }
        }
        if !any_applied && let Some(ref global) = snapshot.global_image_path {
            let path = Path::new(global);
            if path.is_file() {
                let _ = self.set_wallpaper(None, path);
            }
        }
        Ok(())
    }

    fn probe_pause_state(&self) -> WallpaperPauseProbe {
        probe_windows_pause_state()
    }

    fn local_wall_time(&self) -> LocalWallTime {
        // SAFETY: `GetLocalTime` populates a stack `SYSTEMTIME` with no preconditions.
        let st = unsafe { GetLocalTime() };
        LocalWallTime {
            hour: (st.wHour as u8).min(23),
            minute: (st.wMinute as u8).min(59),
            second: (st.wSecond as u8).min(59),
        }
    }
}

fn create_desktop_wallpaper_com() -> Result<IDesktopWallpaper, PlatformError> {
    // SAFETY: `DesktopWallpaper` is the documented Windows 8+ Shell COM coclass.
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }.map_err(|e| {
        PlatformError::OperationFailed(format!("CoCreateInstance(DesktopWallpaper): {e}"))
    })
}

fn resolve_device_path_for(wp: &IDesktopWallpaper, requested_id: &str) -> Option<String> {
    // SAFETY: Queries active monitor count from `IDesktopWallpaper`.
    let count = unsafe { wp.GetMonitorDevicePathCount() }.ok()?;
    for idx in 0..count {
        if let Some(dev) = read_device_path_at(wp, idx)
            && (dev.eq_ignore_ascii_case(requested_id) || dev.contains(requested_id))
        {
            return Some(dev);
        }
    }
    (count == 1)
        .then(|| read_device_path_at(wp, 0))
        .flatten()
        .filter(|d| !d.is_empty())
}

fn read_device_path_at(wp: &IDesktopWallpaper, idx: u32) -> Option<String> {
    // SAFETY: `GetMonitorDevicePathAt` returns a `CoTaskMemAlloc` UTF-16 string freed by `CoTaskMemGuard`.
    let raw = unsafe { wp.GetMonitorDevicePathAt(idx) }.ok()?;
    let guard = crate::win32_raii::CoTaskMemGuard(raw);
    // SAFETY: `guard.0` is valid NUL-terminated UTF-16 while `guard` is alive.
    Some(unsafe { guard.0.to_string() }.unwrap_or_default())
}

fn set_wallpaper_spi_fallback(img_w: &HSTRING) -> Result<(), PlatformError> {
    let flags = SPIF_UPDATEINIFILE | SPIF_SENDWININICHANGE;
    // SAFETY: `img_w` is NUL-terminated UTF-16 for `SPI_SETDESKWALLPAPER`.
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(img_w.as_ptr().cast_mut().cast()),
            flags,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("SPI_SETDESKWALLPAPER: {e}")))
}

pub(crate) const fn rgb_u32_to_colorref(rgb: u32) -> COLORREF {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    COLORREF((b << 16) | (g << 8) | r)
}

pub(crate) const fn to_dw_position(pos: WallpaperPosition) -> DESKTOP_WALLPAPER_POSITION {
    match pos {
        WallpaperPosition::Center => DWPOS_CENTER,
        WallpaperPosition::Tile => DWPOS_TILE,
        WallpaperPosition::Stretch => DWPOS_STRETCH,
        WallpaperPosition::Fit => DWPOS_FIT,
        WallpaperPosition::Fill => DWPOS_FILL,
        WallpaperPosition::Span => DWPOS_SPAN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorref_and_dw_position_conversions_roundtrip() {
        assert_eq!(rgb_u32_to_colorref(0x0033_2211).0, 0x0011_2233);
        assert_eq!(to_dw_position(WallpaperPosition::Span), DWPOS_SPAN);
        let mgr = WindowsWallpaperManager;
        let snap = mgr.capture_snapshot().expect("snapshot");
        assert!(!snap.modified_by_deskr);
        let probe = mgr.probe_pause_state();
        let wt = mgr.local_wall_time();
        assert!(wt.hour <= 23 && wt.minute <= 59 && wt.second <= 59);
        let _ = probe.user_idle_secs;
    }
}
