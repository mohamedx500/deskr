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
use windows::core::{HSTRING, PCWSTR, w};

use crate::wallpaper_pause_probe::probe_windows_pause_state;
use crate::wallpaper_query::{WindowsWallpaperQuery, spi_wallpaper_path};
use crate::wallpaper_stage::{
    read_jpeg_import_quality, stage_high_fidelity_wallpaper, write_jpeg_import_quality,
};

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
            original_jpeg_quality: read_jpeg_import_quality(),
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
        write_jpeg_import_quality(Some(100));
        let staged = stage_high_fidelity_wallpaper(image_path);
        let img_w = HSTRING::from(staged.as_os_str());
        if let Some(mon) = monitor_id {
            let wp = create_desktop_wallpaper_com()?;
            let dev_path = resolve_device_path_for(&wp, mon).ok_or_else(|| {
                PlatformError::OperationFailed(format!("monitor '{mon}' is disconnected"))
            })?;
            let dev_w = HSTRING::from(dev_path);
            // SAFETY: `dev_w` and `img_w` are valid UTF-16 strings for `IDesktopWallpaper::SetWallpaper`.
            return unsafe { wp.SetWallpaper(&dev_w, &img_w) }.map_err(|e| {
                PlatformError::OperationFailed(format!("IDesktopWallpaper::SetWallpaper: {e}"))
            });
        }
        if let Ok(wp) = create_desktop_wallpaper_com() {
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
        write_jpeg_import_quality(snapshot.original_jpeg_quality);
        self.set_background_color(snapshot.original_bg_rgb)?;
        self.set_position(snapshot.original_position)?;
        for step in plan_snapshot_restore(snapshot) {
            match step {
                RestoreStep::SetMonitor(mon, path) => {
                    if let Err(err) = self.set_wallpaper(Some(&mon), Path::new(&path))
                        && !is_disconnected_err(&err)
                    {
                        return Err(err);
                    }
                }
                RestoreStep::ClearMonitor(mon) => {
                    self.clear_wallpaper(Some(&mon))?;
                }
                RestoreStep::SetGlobal(path) => {
                    self.set_wallpaper(None, Path::new(&path))?;
                }
                RestoreStep::ClearGlobal => {
                    self.clear_wallpaper(None)?;
                }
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
    let trimmed = requested_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    // SAFETY: Queries active monitor count from `IDesktopWallpaper`.
    let count = unsafe { wp.GetMonitorDevicePathCount() }.ok()?;
    for idx in 0..count {
        if let Some(dev) = read_device_path_at(wp, idx)
            && !dev.is_empty()
            && dev.eq_ignore_ascii_case(trimmed)
        {
            return Some(dev);
        }
    }
    None
}

impl WindowsWallpaperManager {
    fn clear_wallpaper(&self, monitor_id: Option<&str>) -> Result<(), PlatformError> {
        let _com = StaComGuard::ensure_sta();
        if let Some(mon) = monitor_id {
            let wp = create_desktop_wallpaper_com()?;
            let Some(dev_path) = resolve_device_path_for(&wp, mon) else {
                return Ok(());
            };
            let dev_w = HSTRING::from(dev_path);
            // SAFETY: Clearing wallpaper via empty string on an active monitor restores solid color.
            return unsafe { wp.SetWallpaper(&dev_w, w!("")) }.map_err(|e| {
                PlatformError::OperationFailed(format!(
                    "IDesktopWallpaper::SetWallpaper(clear): {e}"
                ))
            });
        }
        if let Ok(wp) = create_desktop_wallpaper_com() {
            // SAFETY: Empty string with null monitor clears desktop wallpaper to solid color.
            if unsafe { wp.SetWallpaper(PCWSTR::null(), w!("")) }.is_ok() {
                return Ok(());
            }
        }
        set_wallpaper_spi_fallback(&HSTRING::new())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RestoreStep {
    SetMonitor(String, String),
    ClearMonitor(String),
    SetGlobal(String),
    ClearGlobal,
}

fn plan_snapshot_restore(snapshot: &WallpaperSnapshot) -> Vec<RestoreStep> {
    let mut steps = Vec::new();
    let mut any_image = false;
    for entry in &snapshot.per_monitor {
        if let Some(ref p) = entry.image_path
            && Path::new(p).is_file()
        {
            steps.push(RestoreStep::SetMonitor(entry.monitor_id.clone(), p.clone()));
            any_image = true;
        } else if entry.image_path.is_none() {
            steps.push(RestoreStep::ClearMonitor(entry.monitor_id.clone()));
        }
    }
    if !any_image {
        if let Some(ref global) = snapshot.global_image_path
            && Path::new(global).is_file()
        {
            steps.push(RestoreStep::SetGlobal(global.clone()));
        } else {
            steps.push(RestoreStep::ClearGlobal);
        }
    }
    steps
}

fn is_disconnected_err(err: &PlatformError) -> bool {
    matches!(err, PlatformError::OperationFailed(msg) if msg.contains("is disconnected"))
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
        assert!(!probe.screen_off);
        assert!(wt.hour <= 23 && wt.minute <= 59 && wt.second <= 59);
    }

    #[test]
    fn restore_plan_clears_solid_color_desktops_and_empty_monitor_id_does_not_match() {
        let solid = WallpaperSnapshot {
            per_monitor: vec![deskr_core::WallpaperMonitorEntry {
                monitor_id: "MON-1".into(),
                image_path: None,
            }],
            global_image_path: None,
            original_position: WallpaperPosition::Fill,
            original_bg_rgb: 0x112233,
            original_jpeg_quality: None,
            modified_by_deskr: true,
        };
        assert_eq!(
            plan_snapshot_restore(&solid),
            vec![
                RestoreStep::ClearMonitor("MON-1".into()),
                RestoreStep::ClearGlobal
            ]
        );
        let _com = StaComGuard::ensure_sta();
        if let Ok(wp) = create_desktop_wallpaper_com() {
            assert_eq!(resolve_device_path_for(&wp, ""), None);
            assert_eq!(resolve_device_path_for(&wp, "DISCONNECTED_MON_XYZ"), None);
        }
        let mut mgr = WindowsWallpaperManager;
        let err = mgr.set_wallpaper(Some("DISCONNECTED_MON_XYZ"), Path::new(file!()));
        assert!(err.is_err());
    }
}
