//! Pure-Rust wallpaper crop planning, cache-key hashing, and separable premultiplied BGRA8 box blur.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::layout::RectI32;

/// Maximum linear output dimension for downsampled pre-blurred backdrop bitmaps.
pub const MAX_PREBLUR_EDGE_PX: u32 = 960;
/// Safe upper bound on downsampled separable blur radius in pixels.
pub const MAX_PREBLUR_RADIUS_PX: u32 = 128;

/// Desktop wallpaper fit modes matching Windows `DESKTOP_WALLPAPER_POSITION`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperPosition {
    /// Centered at native pixel dimensions with background fill outside.
    Center,
    /// Repeated across the monitor from top-left.
    Tile,
    /// Non-uniformly stretched to fill monitor bounds.
    Stretch,
    /// Uniformly scaled to fit entirely inside monitor bounds (letterboxed).
    Fit,
    /// Uniformly scaled to cover monitor bounds (center-cropped).
    #[default]
    Fill,
    /// Spanned across virtual monitors (treated as cover on local monitor fallback).
    Span,
}

/// Inputs that uniquely determine a cached pre-blurred wallpaper artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreblurCacheKeyInput<'a> {
    /// Normalized wallpaper file path.
    pub wallpaper_path: &'a str,
    /// Wallpaper file modification timestamp (Unix epoch seconds).
    pub mtime_epoch_secs: u64,
    /// Wallpaper file size in bytes.
    pub file_size_bytes: u64,
    /// Monitor bounds in virtual-screen physical pixels.
    pub monitor_bounds_px: RectI32,
    /// Target crop bounds in virtual-screen physical pixels (monitor or box rect).
    pub target_rect_px: RectI32,
    /// Monitor DPI (`96` = 100%).
    pub dpi: u32,
    /// Requested logical blur radius in physical pixels at full scale.
    pub blur_radius_px: u32,
    /// OS wallpaper position/fit mode.
    pub position: WallpaperPosition,
    /// Solid background fallback color (`0x00RRGGBB`) for letterboxed areas.
    pub bg_rgb: u32,
}

/// Computed crop and downsample plan from a source wallpaper into a pre-blur canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreblurCropPlan {
    /// Sub-rectangle inside the source wallpaper image (`width == 0` when purely letterboxed).
    pub src_crop_px: RectI32,
    /// Downsampled output buffer width in pixels (`>= 1`).
    pub canvas_w: u32,
    /// Downsampled output buffer height in pixels (`>= 1`).
    pub canvas_h: u32,
    /// Destination rectangle inside `[0..canvas_w, 0..canvas_h]` covered by the wallpaper.
    pub dest_paste_px: RectI32,
    /// Scaled patch dimensions `(width, height)` for `src_crop_px`.
    pub tile_patch_px: (u32, u32),
    /// Tile phase offset `(x, y)` in canvas pixels relative to `dest_paste_px` top-left.
    pub tile_phase_px: (i32, i32),
    /// Whether `WallpaperPosition::Tile` should repeat the scaled tile across `dest_paste_px`.
    pub tile_repeat: bool,
    /// Blur radius scaled to match the downsampled canvas dimensions.
    pub scaled_blur_radius: u32,
}

/// Serializable `--worker --job preblur:<manifest_json_path>` job specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreblurJobSpec {
    /// Source wallpaper image path on disk.
    pub wallpaper_path: PathBuf,
    /// Destination cached PNG path written atomically (`<out>.tmp` -> `<out>`).
    pub out_png_path: PathBuf,
    /// Monitor bounds in virtual-screen physical pixels.
    pub monitor_bounds_px: RectI32,
    /// Target crop bounds in virtual-screen physical pixels (monitor or box rect).
    pub target_rect_px: RectI32,
    /// Monitor DPI (`96` = 100%).
    pub dpi: u32,
    /// Requested logical blur radius in physical pixels at full scale.
    pub blur_radius_px: u32,
    /// OS wallpaper position/fit mode.
    pub position: WallpaperPosition,
    /// Solid background fallback color (`0x00RRGGBB`) for letterboxed areas.
    pub bg_rgb: u32,
    /// Maximum downsampled linear edge size (`<= MAX_PREBLUR_EDGE_PX`).
    pub max_edge_px: u32,
}

impl PreblurJobSpec {
    /// Serializes this job specification to JSON for `--worker` handoff.
    pub fn to_json_string(&self) -> Result<String, CoreError> {
        serde_json::to_string(self)
            .map_err(|err| CoreError::Serialization(format!("preblur job encode: {err}")))
    }

    /// Parses a JSON manifest string into a [`PreblurJobSpec`], stripping optional UTF-8 BOM.
    pub fn from_json_str(raw: &str) -> Result<Self, CoreError> {
        if raw.len() > 256 * 1024 {
            return Err(CoreError::Validation {
                field: "preblur_job",
                reason: "manifest exceeds 256 KiB".into(),
            });
        }
        let cleaned = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
        serde_json::from_str(cleaned)
            .map_err(|err| CoreError::Serialization(format!("preblur job decode: {err}")))
    }
}

/// Panic-free fuzz entrypoint for `PreblurJobSpec` JSON and crop/blur math (`M2.4`).
pub fn fuzz_parse_preblur_job(raw: &[u8]) {
    if raw.len() <= 256 * 1024
        && let Ok(text) = std::str::from_utf8(raw)
        && let Ok(spec) = PreblurJobSpec::from_json_str(text)
    {
        let _ = map_box_to_wallpaper_crop(
            1920,
            1080,
            spec.monitor_bounds_px,
            spec.target_rect_px,
            spec.position,
            spec.blur_radius_px,
            spec.max_edge_px,
        );
    }
}

pub use crate::preblur_blur::{blur_premul_bgra8, compute_preblur_cache_key};

/// Plans source cropping and downsampling for `target_rect_px` on `monitor_bounds_px`.
#[must_use]
pub fn map_box_to_wallpaper_crop(
    img_w: u32,
    img_h: u32,
    monitor_bounds_px: RectI32,
    target_rect_px: RectI32,
    position: WallpaperPosition,
    blur_radius_px: u32,
    max_edge_px: u32,
) -> PreblurCropPlan {
    let target_w = target_rect_px.width.max(1) as u32;
    let target_h = target_rect_px.height.max(1) as u32;
    let cap = max_edge_px.clamp(16, MAX_PREBLUR_EDGE_PX);
    let scale = downsample_factor(target_w, target_h, cap);
    let canvas_w = ((target_w as f64) * scale).round().max(1.0) as u32;
    let canvas_h = ((target_h as f64) * scale).round().max(1.0) as u32;
    let scaled_blur_radius = if blur_radius_px == 0 {
        0
    } else {
        let max_r = MAX_PREBLUR_RADIUS_PX.min(canvas_w.max(canvas_h));
        ((blur_radius_px as f64) * scale)
            .round()
            .clamp(1.0, max_r as f64) as u32
    };
    if img_w == 0 || img_h == 0 || monitor_bounds_px.width <= 0 || monitor_bounds_px.height <= 0 {
        return empty_plan(canvas_w, canvas_h, scaled_blur_radius);
    }
    if position == WallpaperPosition::Tile {
        return crate::preblur_blur::plan_tile(
            img_w,
            img_h,
            monitor_bounds_px,
            target_rect_px,
            canvas_w,
            canvas_h,
            scaled_blur_radius,
        );
    }
    let placed = placed_image_rect_on_monitor(img_w, img_h, monitor_bounds_px, position);
    plan_from_placed(
        img_w,
        img_h,
        placed,
        target_rect_px,
        canvas_w,
        canvas_h,
        scaled_blur_radius,
    )
}

/// Plans an exact 1:1 (unblurred, full-resolution) wallpaper crop for `target_rect_px` on `monitor_bounds_px`.
#[must_use]
pub fn map_wallpaper_crop_exact(
    img_w: u32,
    img_h: u32,
    monitor_bounds_px: RectI32,
    target_rect_px: RectI32,
    position: WallpaperPosition,
) -> PreblurCropPlan {
    let tw = target_rect_px.width.max(1) as u32;
    let th = target_rect_px.height.max(1) as u32;
    let scale = (4096.0_f64 / f64::from(tw.max(th))).min(1.0);
    let canvas_w = ((f64::from(tw)) * scale).round().max(1.0) as u32;
    let canvas_h = ((f64::from(th)) * scale).round().max(1.0) as u32;
    if img_w == 0 || img_h == 0 || monitor_bounds_px.width <= 0 || monitor_bounds_px.height <= 0 {
        return empty_plan(canvas_w, canvas_h, 0);
    }
    if position == WallpaperPosition::Tile {
        return crate::preblur_blur::plan_tile(
            img_w,
            img_h,
            monitor_bounds_px,
            target_rect_px,
            canvas_w,
            canvas_h,
            0,
        );
    }
    let placed = placed_image_rect_on_monitor(img_w, img_h, monitor_bounds_px, position);
    plan_from_placed(img_w, img_h, placed, target_rect_px, canvas_w, canvas_h, 0)
}

fn downsample_factor(w: u32, h: u32, max_edge: u32) -> f64 {
    let long_edge = w.max(h).max(1) as f64;
    let quarter = 0.25_f64;
    let capped = (max_edge as f64) / long_edge;
    quarter.min(capped).clamp(1.0 / long_edge, 1.0)
}

pub(crate) fn empty_plan(canvas_w: u32, canvas_h: u32, scaled_blur_radius: u32) -> PreblurCropPlan {
    PreblurCropPlan {
        src_crop_px: RectI32 {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
        canvas_w,
        canvas_h,
        dest_paste_px: RectI32 {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
        tile_patch_px: (0, 0),
        tile_phase_px: (0, 0),
        tile_repeat: false,
        scaled_blur_radius,
    }
}

#[derive(Clone, Copy)]
struct RectF64 {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn placed_image_rect_on_monitor(
    img_w: u32,
    img_h: u32,
    mon: RectI32,
    position: WallpaperPosition,
) -> RectF64 {
    let mw = mon.width as f64;
    let mh = mon.height as f64;
    let iw = img_w as f64;
    let ih = img_h as f64;
    let (w, h) = match position {
        WallpaperPosition::Center => (iw, ih),
        WallpaperPosition::Stretch => (mw, mh),
        WallpaperPosition::Fit => {
            let s = (mw / iw).min(mh / ih);
            (iw * s, ih * s)
        }
        WallpaperPosition::Fill | WallpaperPosition::Span | WallpaperPosition::Tile => {
            let s = (mw / iw).max(mh / ih);
            (iw * s, ih * s)
        }
    };
    RectF64 {
        x: (mon.x as f64) + (mw - w) * 0.5,
        y: (mon.y as f64) + (mh - h) * 0.5,
        w: w.max(1.0),
        h: h.max(1.0),
    }
}

fn plan_from_placed(
    img_w: u32,
    img_h: u32,
    placed: RectF64,
    target: RectI32,
    canvas_w: u32,
    canvas_h: u32,
    scaled_blur_radius: u32,
) -> PreblurCropPlan {
    let tx0 = target.x as f64;
    let ty0 = target.y as f64;
    let tx1 = tx0 + (target.width.max(1) as f64);
    let ty1 = ty0 + (target.height.max(1) as f64);
    let ix0 = tx0.max(placed.x);
    let iy0 = ty0.max(placed.y);
    let ix1 = tx1.min(placed.x + placed.w);
    let iy1 = ty1.min(placed.y + placed.h);
    if ix1 <= ix0 || iy1 <= iy0 {
        return empty_plan(canvas_w, canvas_h, scaled_blur_radius);
    }

    let src_crop_px = map_intersection_to_src(img_w, img_h, placed, ix0, iy0, ix1, iy1);
    let dest_paste_px = map_intersection_to_canvas(
        tx0,
        ty0,
        tx1 - tx0,
        ty1 - ty0,
        canvas_w,
        canvas_h,
        ix0,
        iy0,
        ix1,
        iy1,
    );
    PreblurCropPlan {
        src_crop_px,
        canvas_w,
        canvas_h,
        dest_paste_px,
        tile_patch_px: (
            dest_paste_px.width.max(0) as u32,
            dest_paste_px.height.max(0) as u32,
        ),
        tile_phase_px: (0, 0),
        tile_repeat: false,
        scaled_blur_radius,
    }
}

fn map_intersection_to_src(
    img_w: u32,
    img_h: u32,
    placed: RectF64,
    ix0: f64,
    iy0: f64,
    ix1: f64,
    iy1: f64,
) -> RectI32 {
    let sx = (img_w as f64) / placed.w;
    let sy = (img_h as f64) / placed.h;
    let x0 = (((ix0 - placed.x) * sx).floor() as i32).clamp(0, img_w as i32 - 1);
    let y0 = (((iy0 - placed.y) * sy).floor() as i32).clamp(0, img_h as i32 - 1);
    let x1 = (((ix1 - placed.x) * sx).ceil() as i32).clamp(x0 + 1, img_w as i32);
    let y1 = (((iy1 - placed.y) * sy).ceil() as i32).clamp(y0 + 1, img_h as i32);
    RectI32 {
        x: x0,
        y: y0,
        width: (x1 - x0).max(1),
        height: (y1 - y0).max(1),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn map_intersection_to_canvas(
    tx0: f64,
    ty0: f64,
    tw: f64,
    th: f64,
    canvas_w: u32,
    canvas_h: u32,
    ix0: f64,
    iy0: f64,
    ix1: f64,
    iy1: f64,
) -> RectI32 {
    let cx = (canvas_w as f64) / tw.max(1.0);
    let cy = (canvas_h as f64) / th.max(1.0);
    let dx0 = (((ix0 - tx0) * cx).floor() as i32).clamp(0, canvas_w as i32 - 1);
    let dy0 = (((iy0 - ty0) * cy).floor() as i32).clamp(0, canvas_h as i32 - 1);
    let dx1 = (((ix1 - tx0) * cx).ceil() as i32).clamp(dx0 + 1, canvas_w as i32);
    let dy1 = (((iy1 - ty0) * cy).ceil() as i32).clamp(dy0 + 1, canvas_h as i32);
    RectI32 {
        x: dx0,
        y: dy0,
        width: (dx1 - dx0).max(1),
        height: (dy1 - dy0).max(1),
    }
}

#[cfg(test)]
#[path = "preblur_tests.rs"]
mod tests;
