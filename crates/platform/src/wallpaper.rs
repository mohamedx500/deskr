//! OS-agnostic desktop wallpaper query and pre-blurred backdrop codec traits.

use std::path::{Path, PathBuf};

use deskr_core::RectI32;
pub use deskr_core::preblur::{PreblurJobSpec, WallpaperPosition};

use crate::PlatformError;
use crate::icons::DecodedBitmap;

/// Active OS wallpaper state observed for a single monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorWallpaperInfo {
    /// Monitor stable ID (matching `MonitorDescriptor::stable_id` when available).
    pub monitor_id: String,
    /// Monitor bounds in virtual-screen physical pixels.
    pub bounds_px: RectI32,
    /// Active wallpaper image path on disk (`None` for solid color desktops).
    pub image_path: Option<PathBuf>,
    /// File modification timestamp in Unix epoch seconds (`0` if unavailable).
    pub mtime_epoch_secs: u64,
    /// File size in bytes (`0` if unavailable).
    pub file_size_bytes: u64,
    /// OS wallpaper fit/position mode.
    pub position: WallpaperPosition,
    /// Solid desktop background color (`0x00RRGGBB`).
    pub bg_color_rgb: u32,
}

/// Queries active OS desktop wallpaper configuration per monitor without mutating OS state.
pub trait WallpaperQuery: Send + Sync {
    /// Returns per-monitor active wallpaper paths, bounds, fit mode, and background color.
    fn query_monitor_wallpapers(&self) -> Result<Vec<MonitorWallpaperInfo>, PlatformError>;
}

/// Decodes, crops, blurs, and caches wallpaper backdrop PNGs off the resident host.
pub trait PreblurCodec: Send + Sync {
    /// Builds a downsampled pre-blurred PNG cache file atomically from `spec`.
    fn build_blurred_cache_png(&self, spec: &PreblurJobSpec) -> Result<(), PlatformError>;

    /// Decodes a cached pre-blurred PNG into a premultiplied BGRA8 [`DecodedBitmap`].
    fn decode_cached_png_bgra(&self, png_path: &Path) -> Result<DecodedBitmap, PlatformError>;
}
