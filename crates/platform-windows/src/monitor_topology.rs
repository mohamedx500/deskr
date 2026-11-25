//! Physical/virtual monitor enumeration with stable EDID/PnP paths and effective DPI.

use std::collections::HashMap;

use deskr_core::{MonitorDescriptor, RectI32};
use deskr_platform::{MonitorTopologyProvider, PlatformError};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::core::BOOL;

use crate::WindowsDesktopHost;

const MONITORINFOF_PRIMARY: u32 = 1;

/// Enumerates all active monitors sorted deterministically with stable PnP/EDID IDs.
pub fn enumerate_monitors() -> Result<Vec<MonitorDescriptor>, PlatformError> {
    let stable_map = query_display_config_paths();
    let mut raw_list: Vec<MonitorDescriptor> = Vec::new();
    let mut ctx = MonitorEnumCtx {
        stable_map: &stable_map,
        out: &mut raw_list,
    };
    let ptr = (&raw mut ctx) as isize;
    // SAFETY: `enum_monitor_proc` mutates `ctx` strictly during synchronous `EnumDisplayMonitors`.
    let ok = unsafe { EnumDisplayMonitors(None, None, Some(enum_monitor_proc), LPARAM(ptr)) };
    if !ok.as_bool() {
        return Err(PlatformError::OperationFailed(
            "EnumDisplayMonitors returned false".into(),
        ));
    }
    Ok(sort_monitors_deterministically(raw_list))
}

struct MonitorEnumCtx<'a> {
    stable_map: &'a HashMap<String, String>,
    out: &'a mut Vec<MonitorDescriptor>,
}

// SAFETY: Called synchronously by `EnumDisplayMonitors` with `lparam` pointing to `MonitorEnumCtx`.
unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        },
        szDevice: [0u16; 32],
    };
    let mi_ptr = &raw mut info.monitorInfo;
    // SAFETY: `info` has `cbSize = size_of::<MONITORINFOEXW>()`, which is the documented Win32 pattern.
    if !unsafe { GetMonitorInfoW(hmonitor, mi_ptr) }.as_bool() {
        return BOOL(1);
    }
    let gdi_name = utf16_z_to_string(&info.szDevice);
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    // SAFETY: `GetDpiForMonitor` writes effective DPI for `hmonitor`.
    if unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) }
        .is_err()
    {
        dpi_x = 96;
    }

    // SAFETY: `lparam` points to caller's `MonitorEnumCtx` during synchronous `EnumDisplayMonitors`.
    let ctx = unsafe { &mut *(lparam.0 as *mut MonitorEnumCtx<'_>) };
    let stable_id = resolve_stable_id(&gdi_name, ctx.stable_map);
    ctx.out.push(MonitorDescriptor {
        stable_id,
        bounds_px: rect_to_i32(info.monitorInfo.rcMonitor),
        work_area_px: rect_to_i32(info.monitorInfo.rcWork),
        dpi: dpi_x.max(96),
        is_primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
    });
    BOOL(1)
}

fn query_display_config_paths() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut path_count = 0u32;
    let mut mode_count = 0u32;
    // SAFETY: Queries buffer sizes for active DisplayConfig paths.
    if unsafe {
        GetDisplayConfigBufferSizes(
            QDC_ONLY_ACTIVE_PATHS,
            &raw mut path_count,
            &raw mut mode_count,
        )
    } != ERROR_SUCCESS
        || path_count == 0
    {
        return map;
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
    // SAFETY: Buffers are sized by `GetDisplayConfigBufferSizes`.
    let rc = unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &raw mut path_count,
            paths.as_mut_ptr(),
            &raw mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
    };
    if rc != ERROR_SUCCESS {
        return map;
    }
    for path in paths.iter().take(path_count as usize) {
        if let Some((gdi_name, target_path)) = extract_path_names(path) {
            map.entry(gdi_name).or_insert(target_path);
        }
    }
    map
}

fn extract_path_names(path: &DISPLAYCONFIG_PATH_INFO) -> Option<(String, String)> {
    let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: `src.header` is initialized with `GET_SOURCE_NAME` and exact struct size.
    if unsafe { DisplayConfigGetDeviceInfo(&raw mut src.header) } != 0 {
        return None;
    }
    let gdi_name = utf16_z_to_string(&src.viewGdiDeviceName);

    let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: `tgt.header` is initialized with `GET_TARGET_NAME` and exact struct size.
    if unsafe { DisplayConfigGetDeviceInfo(&raw mut tgt.header) } != 0 {
        return None;
    }
    let dev_path = utf16_z_to_string(&tgt.monitorDevicePath);
    if gdi_name.is_empty() || dev_path.is_empty() {
        return None;
    }
    Some((gdi_name, dev_path))
}

pub(crate) fn resolve_stable_id(gdi_name: &str, map: &HashMap<String, String>) -> String {
    if let Some(dev_path) = map.get(gdi_name)
        && !dev_path.is_empty()
    {
        return dev_path.clone();
    }
    let trimmed = gdi_name.trim_start_matches(r"\\.\");
    if trimmed.is_empty() {
        "DISPLAY_UNKNOWN".to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub(crate) fn sort_monitors_deterministically(
    mut list: Vec<MonitorDescriptor>,
) -> Vec<MonitorDescriptor> {
    list.sort();
    list
}

const fn rect_to_i32(r: RECT) -> RectI32 {
    RectI32 {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    }
}

fn utf16_z_to_string(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end])
}

impl MonitorTopologyProvider for WindowsDesktopHost {
    fn enumerate_monitors(&self) -> Result<Vec<MonitorDescriptor>, PlatformError> {
        enumerate_monitors()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_id_prefers_device_path_then_falls_back_to_gdi_device() {
        let mut map = HashMap::new();
        map.insert(
            r"\\.\DISPLAY1".to_owned(),
            r"\\?\DISPLAY#DELA07A#5&1234".to_owned(),
        );
        assert_eq!(
            resolve_stable_id(r"\\.\DISPLAY1", &map),
            r"\\?\DISPLAY#DELA07A#5&1234"
        );
        assert_eq!(resolve_stable_id(r"\\.\DISPLAY2", &map), "DISPLAY2");
    }

    #[test]
    fn live_enumerate_monitors_returns_at_least_one_monitor_with_valid_dpi() {
        let monitors = enumerate_monitors().expect("enumerate_monitors");
        assert!(!monitors.is_empty());
        assert!(
            monitors
                .iter()
                .all(|m| m.dpi >= 96 && m.bounds_px.width > 0)
        );
    }
}
