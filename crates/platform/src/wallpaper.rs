//! OS-agnostic desktop wallpaper query, `IDesktopWallpaper` manager, and pre-blur codec traits.

use std::path::{Path, PathBuf};

pub use deskr_core::preblur::{PreblurJobSpec, WallpaperPosition};
use deskr_core::{LocalWallTime, RectI32, WallpaperSnapshot};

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

/// Event-driven snapshot of fullscreen, desktop occlusion, power-saver, and user-idle conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WallpaperPauseProbe {
    /// A foreground window covers an entire monitor (fullscreen app or game).
    pub fullscreen_active: bool,
    /// Visible uncloaked normal windows cover `>= 95%` of the primary desktop work area.
    pub desktop_covered: bool,
    /// OS Battery Saver / Energy Saver is currently active.
    pub battery_saver_active: bool,
    /// Console display is powered off (`GUID_CONSOLE_DISPLAY_STATE == 0`).
    pub screen_off: bool,
    /// Seconds elapsed since last user keyboard/mouse input (`GetLastInputInfo`).
    pub user_idle_secs: u64,
}

/// Queries active OS desktop wallpaper configuration per monitor without mutating OS state.
pub trait WallpaperQuery: Send + Sync {
    /// Returns per-monitor active wallpaper paths, bounds, fit mode, and background color.
    fn query_monitor_wallpapers(&self) -> Result<Vec<MonitorWallpaperInfo>, PlatformError>;
}

/// Applies and transactionally restores OS desktop wallpapers (`IDesktopWallpaper` on Windows).
pub trait WallpaperManager: WallpaperQuery {
    /// Captures the pre-modification OS wallpaper snapshot for `journal.json`.
    fn capture_snapshot(&self) -> Result<WallpaperSnapshot, PlatformError>;

    /// Sets the wallpaper image for a specific monitor ID (`None` applies across all monitors).
    fn set_wallpaper(
        &mut self,
        monitor_id: Option<&str>,
        image_path: &Path,
    ) -> Result<(), PlatformError>;

    /// Updates the OS wallpaper fit/position mode (`DWPOS_*`).
    fn set_position(&mut self, position: WallpaperPosition) -> Result<(), PlatformError>;

    /// Updates the OS solid desktop background color (`0x00RRGGBB`).
    fn set_background_color(&mut self, rgb: u32) -> Result<(), PlatformError>;

    /// Restores a previously captured [`WallpaperSnapshot`].
    fn restore_snapshot(&mut self, snapshot: &WallpaperSnapshot) -> Result<(), PlatformError>;

    /// Samples fullscreen, covered-desktop, battery-saver, and user-idle conditions on event transitions.
    fn probe_pause_state(&self) -> WallpaperPauseProbe {
        WallpaperPauseProbe::default()
    }

    /// Reads current local wall-clock time (`hour`, `minute`, `second`).
    fn local_wall_time(&self) -> LocalWallTime {
        LocalWallTime {
            hour: 12,
            minute: 0,
            second: 0,
        }
    }
}

/// Decodes, crops, blurs, and caches wallpaper backdrop PNGs off the resident host.
pub trait PreblurCodec: Send + Sync {
    /// Builds a downsampled pre-blurred PNG cache file atomically from `spec`.
    fn build_blurred_cache_png(&self, spec: &PreblurJobSpec) -> Result<(), PlatformError>;

    /// Decodes a cached pre-blurred PNG into a premultiplied BGRA8 [`DecodedBitmap`].
    fn decode_cached_png_bgra(&self, png_path: &Path) -> Result<DecodedBitmap, PlatformError>;
}

/// Active playback configuration for a hardware-accelerated live video wallpaper surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveWallpaperSpec {
    /// Local validated `.mp4`/`.webm` video path on disk.
    pub video_path: PathBuf,
    /// Target desktop bounds in virtual-screen physical pixels.
    pub bounds_px: RectI32,
    /// Desktop root owner handle (`Progman` / `WorkerW`).
    pub desktop_root_hwnd: isize,
    /// Fit mode (`Fill`, `Fit`, `Stretch`, `Span`, etc.).
    pub fit: WallpaperPosition,
    /// Target frame rate cap (`15..=60`).
    pub fps_cap: u16,
}

/// Current lifecycle state of a live video wallpaper player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LivePlaybackState {
    /// Stopped; zero decoder threads, zero GPU surfaces.
    #[default]
    Stopped,
    /// Actively decoding and presenting frames to the desktop layer.
    Playing,
    /// Parked at zero CPU/GPU wakeups due to auto-pause (fullscreen/covered/battery/locked/sleep).
    Paused,
    /// Hardware decode unavailable; static poster fallback active.
    FallbackStatic,
}

/// Hardware-accelerated looping video wallpaper surface pinned below all Deskr desktop layers.
pub trait LiveWallpaperEngine: Send {
    /// Starts or updates live playback for `spec`, reusing the surface when possible.
    fn configure(&mut self, spec: &LiveWallpaperSpec) -> Result<(), PlatformError>;

    /// Immediately pauses (`0%` decode/present wakeups) or resumes playback.
    fn set_paused(&mut self, paused: bool);

    /// Stops playback and destroys all GPU/decoder/window resources immediately.
    fn stop(&mut self);

    /// Re-attaches the live wallpaper window to a new desktop root after Explorer restart.
    fn reattach_desktop_root(&mut self, desktop_root_hwnd: isize);

    /// Pins the live wallpaper surface strictly to the very bottom of Deskr's Z-order stack.
    fn pin_bottom(&self);

    /// Returns the current [`LivePlaybackState`].
    fn playback_state(&self) -> LivePlaybackState;
}
