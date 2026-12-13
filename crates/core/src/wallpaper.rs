//! Local wallpaper configuration, schedules, auto-pause policy, and wall-clock math (`M2.2`).

use std::collections::BTreeMap;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use crate::appearance::validate_color_rgb;
use crate::config_reload::val_err;
use crate::error::CoreError;
use crate::preblur::WallpaperPosition;

/// Minimum slideshow interval in seconds (`1 minute`).
pub const MIN_SLIDESHOW_INTERVAL_SECS: u64 = 60;
/// Maximum slideshow interval in seconds (`7 days`).
pub const MAX_SLIDESHOW_INTERVAL_SECS: u64 = 7 * 86_400;
/// Minimum user-idle auto-pause threshold in seconds.
pub const MIN_USER_IDLE_SECS: u64 = 30;
/// Maximum user-idle auto-pause threshold in seconds (`24 hours`).
pub const MAX_USER_IDLE_SECS: u64 = 86_400;

/// Operating mode for the local `IDesktopWallpaper` engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperMode {
    /// Wallpaper management off; OS wallpaper is untouched (`0` memory/timers).
    #[default]
    Disabled,
    /// Static local image per monitor (with optional default fallback image).
    StaticPerMonitor,
    /// Local folder / imported image slideshow on a coalesced schedule.
    Slideshow,
    /// Automatic day and night wallpaper switching at configured local hours.
    DayNight,
    /// Hardware-accelerated seamless looping live video wallpaper (`Media Foundation` + DComp).
    LiveVideo,
}

/// Schedule policy for `WallpaperMode::Slideshow` (zero polling).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideshowSchedule {
    /// Advance every `N` seconds (`60..=604_800`).
    IntervalSecs(u64),
    /// Advance when crossing any listed local hour (`0..=23`).
    TimeOfDayHours(Vec<u8>),
    /// Advance once when `--host` starts for the session, then sleep indefinitely.
    OnLogin,
}

impl Default for SlideshowSchedule {
    fn default() -> Self {
        Self::IntervalSecs(1800)
    }
}

/// Mandatory event-driven auto-pause rules (`prompt.md` §5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperAutoPausePolicy {
    /// Pause transitions while a fullscreen app or game covers a display.
    pub pause_on_fullscreen: bool,
    /// Pause transitions while visible normal windows cover the desktop work area.
    pub pause_on_covered_desktop: bool,
    /// Pause transitions while OS Battery Saver / Energy Saver is active.
    pub pause_on_battery_saver: bool,
    /// Pause transitions while the display is off, sleeping, or the session is locked.
    pub pause_on_screen_off_or_locked: bool,
    /// Pause transitions inside a Remote Desktop (RDP) session.
    pub pause_on_remote_session: bool,
    /// Pause transitions when the user has been idle past `user_idle_threshold_secs`.
    pub pause_on_user_idle: bool,
    /// Inactivity threshold in seconds (`30..=86_400`).
    pub user_idle_threshold_secs: u64,
}

impl Default for WallpaperAutoPausePolicy {
    fn default() -> Self {
        Self {
            pause_on_fullscreen: true,
            pause_on_covered_desktop: true,
            pause_on_battery_saver: true,
            pause_on_screen_off_or_locked: true,
            pause_on_remote_session: true,
            pause_on_user_idle: true,
            user_idle_threshold_secs: 300,
        }
    }
}

/// Local wallpaper engine configuration (`[wallpaper]` in `config.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperConfig {
    /// Active wallpaper mode (`disabled` by default).
    pub mode: WallpaperMode,
    /// OS fit mode (`fill`, `fit`, `stretch`, `tile`, `center`, `span`).
    pub fit: WallpaperPosition,
    /// Solid background color (`0x00RRGGBB`) behind letterboxed/centered images.
    pub background_rgb: u32,
    /// Per-monitor image paths keyed by `MonitorDescriptor::stable_id` or device path.
    pub per_monitor_images: BTreeMap<String, String>,
    /// Fallback static image path for monitors without an explicit override.
    pub default_image: Option<String>,
    /// Local directories scanned for slideshow candidates.
    pub slideshow_folders: Vec<String>,
    /// Explicitly imported image file paths (e.g., via drag-and-drop).
    pub imported_images: Vec<String>,
    /// Slideshow schedule policy.
    pub schedule: SlideshowSchedule,
    /// Deterministic cycle shuffle toggle.
    pub shuffle: bool,
    /// Daytime wallpaper path for `WallpaperMode::DayNight`.
    pub day_image: Option<String>,
    /// Nighttime wallpaper path for `WallpaperMode::DayNight`.
    pub night_image: Option<String>,
    /// Local hour (`0..=23`) when daytime begins.
    pub day_start_hour: u8,
    /// Local hour (`0..=23`) when nighttime begins.
    pub night_start_hour: u8,
    /// Local MP4/WebM video path for `WallpaperMode::LiveVideo`.
    pub live_video_path: Option<String>,
    /// Optional static poster image applied underneath `LiveVideo` for DWM/Safe Mode fallback.
    pub live_poster_path: Option<String>,
    /// Target frame rate cap for `WallpaperMode::LiveVideo` (`15..=60`, default `30`).
    pub live_fps_cap: u16,
    /// Auto-pause policy.
    pub auto_pause: WallpaperAutoPausePolicy,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            mode: WallpaperMode::Disabled,
            fit: WallpaperPosition::Fill,
            background_rgb: 0x000000,
            per_monitor_images: BTreeMap::new(),
            default_image: None,
            slideshow_folders: Vec::new(),
            imported_images: Vec::new(),
            schedule: SlideshowSchedule::default(),
            shuffle: false,
            day_image: None,
            night_image: None,
            day_start_hour: 7,
            night_start_hour: 19,
            live_video_path: None,
            live_poster_path: None,
            live_fps_cap: 30,
            auto_pause: WallpaperAutoPausePolicy::default(),
        }
    }
}

impl WallpaperConfig {
    /// Validates schedule bounds, local hours, color range, live FPS cap, and idle thresholds.
    pub fn validate(&self) -> Result<(), CoreError> {
        validate_color_rgb("wallpaper.background_rgb", Some(self.background_rgb))?;
        if !(crate::live_wallpaper::MIN_LIVE_FPS_CAP..=crate::live_wallpaper::MAX_LIVE_FPS_CAP)
            .contains(&self.live_fps_cap)
        {
            return Err(val_err(
                "wallpaper.live_fps_cap",
                "live_fps_cap must be within 15..=60",
            ));
        }
        if self.day_start_hour > 23 || self.night_start_hour > 23 {
            return Err(val_err("wallpaper.hours", "hours must be within 0..=23"));
        }
        if self.day_start_hour == self.night_start_hour {
            return Err(val_err(
                "wallpaper.hours",
                "day_start_hour and night_start_hour must differ",
            ));
        }
        if !(MIN_USER_IDLE_SECS..=MAX_USER_IDLE_SECS)
            .contains(&self.auto_pause.user_idle_threshold_secs)
        {
            return Err(val_err(
                "wallpaper.auto_pause.user_idle_threshold_secs",
                "must be within 30..=86400 seconds",
            ));
        }
        match &self.schedule {
            SlideshowSchedule::IntervalSecs(secs) => {
                if !(MIN_SLIDESHOW_INTERVAL_SECS..=MAX_SLIDESHOW_INTERVAL_SECS).contains(secs) {
                    return Err(val_err(
                        "wallpaper.schedule",
                        "interval must be within 60..=604800 seconds",
                    ));
                }
            }
            SlideshowSchedule::TimeOfDayHours(hours) => {
                if hours.is_empty() || hours.len() > 24 || hours.iter().any(|&h| h > 23) {
                    return Err(val_err(
                        "wallpaper.schedule",
                        "time_of_day_hours must contain 1..=24 hours in 0..=23",
                    ));
                }
            }
            SlideshowSchedule::OnLogin => {}
        }
        validate_wallpaper_paths(self)?;
        Ok(())
    }
}

fn validate_wallpaper_paths(cfg: &WallpaperConfig) -> Result<(), CoreError> {
    if let Some(ref p) = cfg.default_image {
        reject_parent_dir("wallpaper.default_image", p)?;
    }
    if let Some(ref p) = cfg.day_image {
        reject_parent_dir("wallpaper.day_image", p)?;
    }
    if let Some(ref p) = cfg.night_image {
        reject_parent_dir("wallpaper.night_image", p)?;
    }
    if let Some(ref p) = cfg.live_video_path {
        reject_parent_dir("wallpaper.live_video_path", p)?;
    }
    if let Some(ref p) = cfg.live_poster_path {
        reject_parent_dir("wallpaper.live_poster_path", p)?;
    }
    for p in &cfg.slideshow_folders {
        reject_parent_dir("wallpaper.slideshow_folders", p)?;
    }
    for p in &cfg.imported_images {
        reject_parent_dir("wallpaper.imported_images", p)?;
    }
    for p in cfg.per_monitor_images.values() {
        reject_parent_dir("wallpaper.per_monitor_images", p)?;
    }
    Ok(())
}

fn reject_parent_dir(field: &'static str, raw: &str) -> Result<(), CoreError> {
    let trimmed = raw.trim();
    let has_parent_segment = trimmed.split(['/', '\\']).any(|seg| seg == "..");
    if trimmed.is_empty()
        || has_parent_segment
        || Path::new(trimmed)
            .components()
            .any(|c| c == Component::ParentDir)
    {
        return Err(val_err(field, "path must be non-empty without '..'"));
    }
    Ok(())
}

/// Local wall-clock time (`00:00:00..=23:59:59`) used for deterministic schedule math.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalWallTime {
    /// Hour (`0..=23`).
    pub hour: u8,
    /// Minute (`0..=59`).
    pub minute: u8,
    /// Second (`0..=59`).
    pub second: u8,
}

impl LocalWallTime {
    /// Total elapsed seconds since local midnight (`0..86_400`).
    #[must_use]
    pub const fn seconds_since_midnight(self) -> u32 {
        let h = if self.hour > 23 { 23 } else { self.hour } as u32;
        let m = if self.minute > 59 { 59 } else { self.minute } as u32;
        let s = if self.second > 59 { 59 } else { self.second } as u32;
        h * 3600 + m * 60 + s
    }

    /// Returns `true` when `self` falls inside `[day_start_hour, night_start_hour)`.
    #[must_use]
    pub const fn is_daytime(self, day_start_hour: u8, night_start_hour: u8) -> bool {
        let h = if self.hour > 23 { 23 } else { self.hour };
        if day_start_hour < night_start_hour {
            h >= day_start_hour && h < night_start_hour
        } else {
            h >= day_start_hour || h < night_start_hour
        }
    }

    /// Returns exact positive seconds until the next occurrence of `target_hour:00:00` (`1..=86_400`).
    #[must_use]
    pub const fn secs_until_hour(self, target_hour: u8) -> u64 {
        let now_s = self.seconds_since_midnight();
        let target_s = (if target_hour > 23 { 0 } else { target_hour } as u32) * 3600;
        let diff = if target_s > now_s {
            target_s - now_s
        } else {
            86_400 - (now_s - target_s)
        };
        diff as u64
    }

    /// Returns exact positive seconds until the soonest hour in `hours` (`None` if `hours` is empty).
    #[must_use]
    pub fn secs_until_next_hour_in(self, hours: &[u8]) -> Option<u64> {
        hours
            .iter()
            .copied()
            .filter(|&h| h <= 23)
            .map(|h| self.secs_until_hour(h))
            .min()
    }
}

/// Returns `true` when `path` ends with a supported local raster wallpaper extension.
#[must_use]
pub fn is_supported_wallpaper_extension(path: &str) -> bool {
    let Some((_, ext)) = path.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff" | "jfif"
    )
}

#[cfg(test)]
#[path = "wallpaper_tests.rs"]
mod tests;
