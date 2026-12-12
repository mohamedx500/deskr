//! Host-side live video wallpaper bounds computation and Media Foundation sync helper.
#![cfg(windows)]

use std::path::PathBuf;

use deskr_core::{MonitorDescriptor, RectI32, WallpaperConfig, WallpaperMode, WallpaperPosition};
use deskr_platform::{LiveWallpaperEngine, LiveWallpaperSpec};
use deskr_platform_windows::live_wallpaper_engine::WindowsLiveWallpaperEngine;

/// Synchronizes `WindowsLiveWallpaperEngine` with current config, auto-pause state, and monitors.
pub(crate) fn sync_host_live_wallpaper(
    engine: &mut WindowsLiveWallpaperEngine,
    config: &WallpaperConfig,
    paused: bool,
    safe_mode: bool,
    headless: bool,
    desktop_root_hwnd: Option<isize>,
    monitors: &[MonitorDescriptor],
) {
    let Some(video_str) = config.live_video_path.as_deref() else {
        engine.stop();
        return;
    };
    if headless || safe_mode || config.mode != WallpaperMode::LiveVideo {
        engine.stop();
        return;
    }
    let video_path = PathBuf::from(video_str);
    if !video_path.is_file() {
        engine.stop();
        return;
    }
    let Some(bounds_px) = resolve_live_bounds_px(monitors, config.fit) else {
        return;
    };
    let spec = LiveWallpaperSpec {
        video_path,
        bounds_px,
        desktop_root_hwnd: desktop_root_hwnd.unwrap_or(0),
        fit: config.fit,
        fps_cap: config.live_fps_cap.clamp(15, 60),
    };
    if let Err(err) = engine.configure(&spec) {
        tracing::warn!(error = %err, "live wallpaper hardware engine failed; static poster fallback active");
        return;
    }
    engine.set_paused(paused);
    engine.pin_bottom();
}

fn resolve_live_bounds_px(
    monitors: &[MonitorDescriptor],
    fit: WallpaperPosition,
) -> Option<RectI32> {
    if fit == WallpaperPosition::Span && monitors.len() > 1 {
        let min_x = monitors.iter().map(|m| m.bounds_px.x).min()?;
        let min_y = monitors.iter().map(|m| m.bounds_px.y).min()?;
        let max_x = monitors
            .iter()
            .map(|m| m.bounds_px.x.saturating_add(m.bounds_px.width))
            .max()?;
        let max_y = monitors
            .iter()
            .map(|m| m.bounds_px.y.saturating_add(m.bounds_px.height))
            .max()?;
        return Some(RectI32 {
            x: min_x,
            y: min_y,
            width: max_x.saturating_sub(min_x).max(1),
            height: max_y.saturating_sub(min_y).max(1),
        });
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .map(|m| m.bounds_px)
}
