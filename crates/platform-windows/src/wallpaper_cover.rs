//! Full-resolution 1:1 desktop wallpaper cover capture for flicker-free `SHELLDLL_DefView` handoffs.

use deskr_core::RectI32;
use deskr_core::preblur::{WallpaperPosition, map_wallpaper_crop_exact};
use deskr_platform::{DecodedBitmap, MonitorWallpaperInfo, PlatformError, WallpaperQuery};

use crate::wallpaper_query::WindowsWallpaperQuery;
use crate::wic_preblur::{
    StaComGuard, build_canvas_bgra, create_wic_factory, decode_first_frame, frame_size,
};

/// Opaque wallpaper-backed cover pixels matching the target desktop work area 1:1.
#[derive(Debug, Clone)]
pub struct WallpaperCoverData {
    /// Solid desktop background fallback color (`0x00RRGGBB`).
    pub bg_rgb: u32,
    /// Optional 1:1 unblurred premultiplied `BGRA8` wallpaper cropped to `work_area_px`.
    pub bitmap: Option<DecodedBitmap>,
}

/// Captures an exact 1:1 unblurred wallpaper cover matching `work_area_px` using live
/// `IDesktopWallpaper` settings and WIC (`IWICImagingFactory`), falling back cleanly to the
/// solid desktop background color when no wallpaper image is active.
#[must_use]
pub fn capture_work_area_wallpaper_cover(work_area_px: RectI32) -> WallpaperCoverData {
    let Ok(wallpapers) = WindowsWallpaperQuery.query_monitor_wallpapers() else {
        return WallpaperCoverData {
            bg_rgb: 0x0010_141C,
            bitmap: None,
        };
    };
    let Some(info) = select_monitor_wallpaper(&wallpapers, work_area_px) else {
        return WallpaperCoverData {
            bg_rgb: 0x0010_141C,
            bitmap: None,
        };
    };
    let bg_rgb = info.bg_color_rgb;
    let Some(path) = info.image_path.as_deref() else {
        return WallpaperCoverData {
            bg_rgb,
            bitmap: None,
        };
    };
    let monitor_bounds = if info.position == WallpaperPosition::Span && wallpapers.len() > 1 {
        union_monitor_bounds(&wallpapers)
    } else {
        info.bounds_px
    };
    let bitmap =
        decode_exact_wallpaper_bitmap(path, monitor_bounds, work_area_px, info.position, bg_rgb)
            .ok();
    WallpaperCoverData { bg_rgb, bitmap }
}

fn decode_exact_wallpaper_bitmap(
    path: &std::path::Path,
    monitor_bounds_px: RectI32,
    work_area_px: RectI32,
    position: WallpaperPosition,
    bg_rgb: u32,
) -> Result<DecodedBitmap, PlatformError> {
    let _com = StaComGuard::ensure_sta();
    let factory = create_wic_factory()?;
    let frame = decode_first_frame(&factory, path)?;
    let (img_w, img_h) = frame_size(&frame)?;
    let plan = map_wallpaper_crop_exact(img_w, img_h, monitor_bounds_px, work_area_px, position);
    let pixels = build_canvas_bgra(&factory, &frame, &plan, bg_rgb)?;
    let bmp = DecodedBitmap {
        width: plan.canvas_w,
        height: plan.canvas_h,
        pixels,
        is_thumbnail: false,
    };
    if !bmp.is_valid_premultiplied() {
        return Err(PlatformError::OperationFailed(
            "wallpaper cover failed premultiplied BGRA8 validation".into(),
        ));
    }
    Ok(bmp)
}

fn select_monitor_wallpaper(
    wallpapers: &[MonitorWallpaperInfo],
    work_area_px: RectI32,
) -> Option<&MonitorWallpaperInfo> {
    let cx = work_area_px.x.saturating_add(work_area_px.width / 2);
    let cy = work_area_px.y.saturating_add(work_area_px.height / 2);
    wallpapers
        .iter()
        .find(|w| {
            let b = w.bounds_px;
            cx >= b.x
                && cy >= b.y
                && cx < b.x.saturating_add(b.width)
                && cy < b.y.saturating_add(b.height)
        })
        .or_else(|| wallpapers.first())
}

fn union_monitor_bounds(wallpapers: &[MonitorWallpaperInfo]) -> RectI32 {
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for w in wallpapers {
        min_x = min_x.min(w.bounds_px.x);
        min_y = min_y.min(w.bounds_px.y);
        max_x = max_x.max(w.bounds_px.x.saturating_add(w.bounds_px.width));
        max_y = max_y.max(w.bounds_px.y.saturating_add(w.bounds_px.height));
    }
    RectI32 {
        x: min_x,
        y: min_y,
        width: max_x.saturating_sub(min_x).max(1),
        height: max_y.saturating_sub(min_y).max(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_work_area_wallpaper_cover_returns_valid_premultiplied_cover() {
        let cover = capture_work_area_wallpaper_cover(RectI32::new(0, 0, 320, 180));
        if let Some(bmp) = cover.bitmap {
            assert_eq!(bmp.width, 320);
            assert_eq!(bmp.height, 180);
            assert!(bmp.is_valid_premultiplied());
        }
    }
}
