//! Read-only live Windows Explorer desktop icon metrics (`IFolderView2`, `GetSpacing`, `SPI_GETICONTITLELOGFONT`).

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{ClientToScreen, LOGFONTW};
use windows::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows::Win32::UI::Shell::{FOLDERVIEWMODE, IFolderView, IFolderView2};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETICONTITLELOGFONT, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::Interface;

use crate::desktop_hierarchy::detect_desktop_hierarchy;
use crate::icon_extract::ComApartmentGuard;
use crate::shell_desktop_view::open_desktop_folder_view;

/// Live native Windows Explorer desktop view metrics read purely via documented COM/Win32 APIs.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeDesktopMetrics {
    /// Native Explorer `FOLDERVIEWMODE` (e.g., `FVM_ICON = 1`, `FVM_SMALLICON = 2`).
    pub view_mode: i32,
    /// Exact native icon glyph size in physical pixels from `IFolderView2::GetViewModeAndIconSize`.
    pub icon_size_px: i32,
    /// Exact native horizontal & vertical icon cell spacing in physical pixels from `IFolderView::GetSpacing`.
    pub spacing_px: Option<(i32, i32)>,
    /// Virtual-screen physical pixel origin of `SysListView32`'s client area (`ClientToScreen(0, 0)`).
    pub listview_origin_px: (i32, i32),
    /// Native desktop icon title font family from `SPI_GETICONTITLELOGFONT` (e.g., `"Segoe UI"`).
    pub label_font_family: String,
    /// Native desktop icon title font pixel height from `SPI_GETICONTITLELOGFONT` (`lfHeight.abs()`).
    pub label_font_size_px: f32,
    /// Native desktop icon title font weight from `SPI_GETICONTITLELOGFONT` (e.g., `400`).
    pub label_font_weight: u16,
}

impl Default for NativeDesktopMetrics {
    fn default() -> Self {
        Self {
            view_mode: 1,
            icon_size_px: 48,
            spacing_px: None,
            listview_origin_px: (0, 0),
            label_font_family: "Segoe UI".to_owned(),
            label_font_size_px: 12.0,
            label_font_weight: 400,
        }
    }
}

/// Queries live Windows Explorer desktop icon size, cell spacing, client origin, and icon title font.
#[must_use]
pub fn read_native_desktop_metrics(dpi: u32) -> NativeDesktopMetrics {
    let mut metrics = default_metrics_for_dpi(dpi);
    metrics.listview_origin_px = query_listview_client_origin_px();
    if let Some((family, height_px, weight)) = query_icon_title_logfont(dpi) {
        metrics.label_font_family = family;
        metrics.label_font_size_px = height_px;
        metrics.label_font_weight = weight;
    }
    if let Ok(_com) = ComApartmentGuard::init_sta()
        && let Ok((folder_view, _)) = open_desktop_folder_view()
    {
        populate_folder_view_metrics(&folder_view, &mut metrics);
    }
    metrics
}

pub(super) fn query_listview_client_origin_px() -> (i32, i32) {
    let Ok(h) = detect_desktop_hierarchy() else {
        return (0, 0);
    };
    let Some(lv_raw) = h.listview_hwnd else {
        return (0, 0);
    };
    let lv = HWND(lv_raw as *mut std::ffi::c_void);
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `ClientToScreen` reads client origin of the queried `SysListView32` HWND into `pt`.
    let ok = unsafe { ClientToScreen(lv, &raw mut pt) }.as_bool();
    if ok { (pt.x, pt.y) } else { (0, 0) }
}

fn default_metrics_for_dpi(dpi: u32) -> NativeDesktopMetrics {
    let scale = dpi.max(96) as i32;
    let px = |dip: i32| ((dip * scale) + 48) / 96;
    NativeDesktopMetrics {
        icon_size_px: px(48).max(16),
        label_font_size_px: (12.0 * (dpi.max(96) as f32 / 96.0)).max(9.0),
        ..NativeDesktopMetrics::default()
    }
}

fn populate_folder_view_metrics(folder_view: &IFolderView, out: &mut NativeDesktopMetrics) {
    if let Ok(fv2) = folder_view.cast::<IFolderView2>() {
        let mut mode = FOLDERVIEWMODE::default();
        let mut icon_sz = 0i32;
        // SAFETY: `fv2` is a live COM `IFolderView2`; writes view mode and icon size in pixels.
        if unsafe { fv2.GetViewModeAndIconSize(&raw mut mode, &raw mut icon_sz) }.is_ok()
            && (16..=256).contains(&icon_sz)
        {
            out.view_mode = mode.0;
            out.icon_size_px = icon_sz;
        }
    }
    let mut spacing = POINT::default();
    // SAFETY: `folder_view` is a live COM `IFolderView`; `GetSpacing` writes `(cx, cy)` cell pitch.
    if unsafe { folder_view.GetSpacing(&raw mut spacing) }.is_ok()
        && (32..=400).contains(&spacing.x)
        && (32..=400).contains(&spacing.y)
    {
        out.spacing_px = Some((spacing.x, spacing.y));
    }
}

/// Classifies an `IFolderView` desktop item, recognizing both pure virtual CLSIDs (`::{...}`) and
/// shell-namespace desktop icons whose full parsing path points outside Desktop (e.g. User's Files
/// `{59031a47-3f72-44a7-89c5-5595fe6b30ee}`).
pub(crate) fn classify_desktop_shell_identity(
    full_parsing_name: &str,
    infolder_parsing_name: Option<&str>,
) -> deskr_core::ShellItemIdentity {
    if full_parsing_name.starts_with("::") {
        return deskr_core::ShellItemIdentity::virtual_shell(full_parsing_name);
    }
    if let Some(rel) = infolder_parsing_name
        && rel.starts_with("::")
    {
        return deskr_core::ShellItemIdentity::virtual_shell(rel);
    }
    let path = std::path::Path::new(full_parsing_name);
    let is_dir = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
    crate::shell_desktop_view::build_filesystem_or_shortcut_identity(path, is_dir)
}

fn query_icon_title_logfont(dpi: u32) -> Option<(String, f32, u16)> {
    let mut lf = LOGFONTW::default();
    let size = u32::try_from(std::mem::size_of::<LOGFONTW>()).ok()?;
    let eff_dpi = dpi.max(96);
    // SAFETY: `SystemParametersInfoForDpi(SPI_GETICONTITLELOGFONT)` writes a DPI-scaled `LOGFONTW`.
    let ok = unsafe {
        SystemParametersInfoForDpi(
            SPI_GETICONTITLELOGFONT.0,
            size,
            Some((&raw mut lf).cast()),
            0,
            eff_dpi,
        )
    }
    .is_ok()
        || {
            // SAFETY: Fallback to system-DPI `SystemParametersInfoW(SPI_GETICONTITLELOGFONT)`.
            unsafe {
                SystemParametersInfoW(
                    SPI_GETICONTITLELOGFONT,
                    size,
                    Some((&raw mut lf).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )
            }
            .is_ok()
        };
    if !ok {
        return None;
    }
    let end = lf
        .lfFaceName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(lf.lfFaceName.len());
    let family = String::from_utf16_lossy(&lf.lfFaceName[..end])
        .trim()
        .to_owned();
    let height_px = lf.lfHeight.unsigned_abs() as f32;
    let weight = u16::try_from(lf.lfWeight.clamp(100, 900)).unwrap_or(400);
    if family.is_empty() || height_px < 6.0 || height_px > 96.0 {
        return None;
    }
    Some((family, height_px, weight))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icon_extract::WindowsIconProvider;
    use deskr_platform::{IconProvider, IconRequest, IconRequestKind};

    #[test]
    fn classify_desktop_shell_identity_preserves_users_files_clsid() {
        let uf = classify_desktop_shell_identity(
            r"C:\Users\moham",
            Some("::{59031A47-3F72-44A7-89C5-5595FE6B30EE}"),
        );
        assert_eq!(
            uf,
            deskr_core::ShellItemIdentity::VirtualShell {
                parsing_name: "::{59031A47-3F72-44A7-89C5-5595FE6B30EE}".to_owned(),
                clsid: Some("{59031A47-3F72-44A7-89C5-5595FE6B30EE}".to_owned()),
            }
        );
        let rb = classify_desktop_shell_identity(
            "::{645FF040-5081-101B-9F08-00AA002F954E}",
            Some("::{645FF040-5081-101B-9F08-00AA002F954E}"),
        );
        assert!(rb.is_virtual());
        let file =
            classify_desktop_shell_identity(r"C:\Users\moham\Desktop\notes.txt", Some("notes.txt"));
        assert!(!file.is_virtual());
    }

    #[test]
    fn live_native_desktop_metrics_and_users_files_clsid_are_valid() {
        let m = read_native_desktop_metrics(96);
        assert!(m.icon_size_px >= 16 && m.icon_size_px <= 256);
        assert!(!m.label_font_family.is_empty());
        assert!(m.label_font_size_px >= 8.0 && m.label_font_size_px <= 64.0);
        // Verify IShellItemImageFactory extracts a real icon for CLSID_UsersFilesFolder.
        let req = IconRequest {
            path: std::path::PathBuf::from("::{59031a47-3f72-44a7-89c5-5595fe6b30ee}"),
            source_hint: None,
            target_px: m.icon_size_px as u32,
            kind: IconRequestKind::IconOrThumbnail,
            crop_square: false,
        };
        let bmp = WindowsIconProvider.extract_icon(&req);
        assert!(
            bmp.is_ok(),
            "CLSID_UsersFilesFolder icon extraction failed: {bmp:?}"
        );
    }
}
