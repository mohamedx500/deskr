//! Bounded disk LRU pruning for pre-blurred wallpaper PNG cache entries.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use deskr_core::{PreblurCacheKeyInput, compute_preblur_cache_key, normalize_path_key};
use deskr_platform::{MonitorWallpaperInfo, PreblurCodec};
use deskr_ui_kit::{BitmapId, BitmapPixelFormat, BitmapUpload, RendererBackend};

pub(crate) fn slot_cache_key(
    info: &MonitorWallpaperInfo,
    img_path: &Path,
    dpi: u32,
    blur_radius_px: u32,
) -> String {
    let norm_path = normalize_path_key(&img_path.to_string_lossy());
    compute_preblur_cache_key(&PreblurCacheKeyInput {
        wallpaper_path: &norm_path,
        mtime_epoch_secs: info.mtime_epoch_secs,
        file_size_bytes: info.file_size_bytes,
        monitor_bounds_px: info.bounds_px,
        target_rect_px: info.bounds_px,
        dpi: dpi.max(96),
        blur_radius_px,
        position: info.position,
        bg_rgb: info.bg_color_rgb,
    })
}

pub(crate) fn try_load_cached_gpu_bitmap(
    codec: &dyn PreblurCodec,
    renderer: &mut dyn RendererBackend,
    png_path: &Path,
    epoch: u64,
) -> Option<(BitmapId, u64, u32, u32)> {
    if !png_path.is_file() {
        return None;
    }
    if let Ok(decoded) = codec.decode_cached_png_bgra(png_path)
        && let Ok(bmp) = renderer.upload_bitmap(BitmapUpload {
            width: decoded.width,
            height: decoded.height,
            stride: decoded.width * 4,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &decoded.pixels,
        })
    {
        return Some((bmp, epoch, decoded.width, decoded.height));
    }
    let _ = fs::remove_file(png_path);
    None
}

/// Prunes stale `.tmp`/`.job.json` files (startup cleanup) and enforces `.png` LRU caps.
pub fn prune_preblur_cache_dir(dir: &Path, max_entries: usize, max_bytes: u64) {
    prune_preblur_dir_inner(dir, max_entries, max_bytes, true);
}

/// Enforces `.png` entry and byte LRU caps during runtime without deleting active `.tmp`/`.job.json` files.
pub(crate) fn prune_preblur_png_lru(dir: &Path, max_entries: usize, max_bytes: u64) {
    prune_preblur_dir_inner(dir, max_entries, max_bytes, false);
}

fn prune_preblur_dir_inner(
    dir: &Path,
    max_entries: usize,
    max_bytes: u64,
    prune_stale_artifacts: bool,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut pngs: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if prune_stale_artifacts && (name.ends_with(".tmp") || name.ends_with(".job.json")) {
            let _ = fs::remove_file(&path);
            continue;
        }
        if name.ends_with(".png")
            && let Ok(meta) = entry.metadata()
        {
            let size = meta.len();
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total_bytes = total_bytes.saturating_add(size);
            pngs.push((path, size, modified));
        }
    }
    evict_oldest_pngs(pngs, total_bytes, max_entries, max_bytes);
}

fn evict_oldest_pngs(
    mut pngs: Vec<(PathBuf, u64, SystemTime)>,
    mut total_bytes: u64,
    max_entries: usize,
    max_bytes: u64,
) {
    pngs.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    let mut count = pngs.len();
    for (path, size, _) in pngs {
        if count <= max_entries && total_bytes <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            count = count.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(size);
        }
    }
}
