//! Control Center wallpaper action handlers (`M2.2`).

use deskr_core::{SlideshowSchedule, WallpaperAutoPausePolicy, WallpaperMode};
use deskr_ipc::IpcRequest;

use crate::CenterError;
use crate::actions::send_checked;
use crate::bridge::CenterPlatformBridge;
use crate::state::{CenterAction, CenterState};

pub(crate) fn apply_wallpaper_action(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    if apply_autopause_toggle(&mut state.config.wallpaper.auto_pause, &action) {
        let _ = send_checked(
            bridge,
            IpcRequest::UpdateConfig(Box::new(state.config.clone())),
        )?;
        state.refresh_from_host(bridge)?;
        return Ok(true);
    }
    if let Some(done) = dispatch_wallpaper_rpc(state, &action, bridge)? {
        return Ok(done);
    }
    match action {
        CenterAction::ApplyPreviewedWallpaper => apply_previewed_static_wallpaper(state),
        CenterAction::ApplyPreviewedDayNight => apply_previewed_day_night_pair(state),
        CenterAction::SetWallpaperMode(mode) => state.config.wallpaper.mode = mode,
        CenterAction::SetWallpaperFit(fit) => state.config.wallpaper.fit = fit,
        CenterAction::CycleWallpaperSchedule => {
            state.config.wallpaper.schedule = match state.config.wallpaper.schedule {
                SlideshowSchedule::IntervalSecs(_) => {
                    SlideshowSchedule::TimeOfDayHours(vec![8, 13, 18, 22])
                }
                SlideshowSchedule::TimeOfDayHours(_) => SlideshowSchedule::OnLogin,
                SlideshowSchedule::OnLogin => SlideshowSchedule::IntervalSecs(1800),
            };
        }
        CenterAction::ToggleWallpaperShuffle => {
            state.config.wallpaper.shuffle = !state.config.wallpaper.shuffle;
        }
        _ => return Ok(false),
    }
    let _ = send_checked(
        bridge,
        IpcRequest::UpdateConfig(Box::new(state.config.clone())),
    )?;
    state.refresh_from_host(bridge)?;
    Ok(true)
}

fn dispatch_wallpaper_rpc(
    state: &mut CenterState,
    action: &CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<Option<bool>, CenterError> {
    match action {
        CenterAction::PreviewWallpaper(path) => {
            state.preview_wallpaper_path = Some(path.clone());
            Ok(Some(true))
        }
        CenterAction::NextWallpaperSlide => {
            let _ = send_checked(bridge, IpcRequest::NextWallpaperSlide)?;
            state.refresh_from_host(bridge)?;
            Ok(Some(true))
        }
        CenterAction::ImportPicturesFolder => {
            let _ = send_checked(
                bridge,
                IpcRequest::ImportWallpaperPaths { paths: Vec::new() },
            )?;
            state.refresh_from_host(bridge)?;
            Ok(Some(true))
        }
        CenterAction::PickWallpaperPaths => {
            import_and_refresh(state, bridge.pick_wallpaper_files(), bridge).map(Some)
        }
        CenterAction::DropWallpaperFiles(paths) => {
            let raw: Vec<String> = paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            import_and_refresh(state, raw, bridge).map(Some)
        }
        _ => Ok(None),
    }
}

fn import_and_refresh(
    state: &mut CenterState,
    paths: Vec<String>,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    if !paths.is_empty() {
        if let Some(first) = paths.first() {
            state.preview_wallpaper_path = Some(first.clone());
        }
        let resp = send_checked(bridge, IpcRequest::ImportWallpaperPaths { paths })?;
        if let deskr_ipc::IpcResponse::WallpaperStatus(ws) = resp {
            let label = state.catalog().center.wp_candidates;
            state.status_banner = Some(format!("{label}: {}", ws.candidate_count));
        }
        state.refresh_from_host(bridge)?;
    }
    Ok(true)
}

fn apply_previewed_static_wallpaper(state: &mut CenterState) {
    let Some(chosen) = state.effective_preview_wallpaper_path() else {
        return;
    };
    state.config.wallpaper.mode = WallpaperMode::StaticPerMonitor;
    state.config.wallpaper.default_image = Some(chosen.clone());
    if !state
        .config
        .wallpaper
        .imported_images
        .iter()
        .any(|p| p == &chosen)
    {
        state.config.wallpaper.imported_images.push(chosen.clone());
    }
    state.preview_wallpaper_path = Some(chosen);
}

fn apply_previewed_day_night_pair(state: &mut CenterState) {
    let Some(chosen) = state.effective_preview_wallpaper_path() else {
        return;
    };
    let night = state
        .available_wallpapers
        .iter()
        .find(|w| w.path.to_string_lossy() == chosen)
        .and_then(|w| w.night_pair_path.as_ref())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| chosen.clone());
    state.config.wallpaper.mode = WallpaperMode::DayNight;
    state.config.wallpaper.day_image = Some(chosen.clone());
    state.config.wallpaper.night_image = Some(night);
    state.config.wallpaper.default_image = Some(chosen);
}

fn apply_autopause_toggle(ap: &mut WallpaperAutoPausePolicy, action: &CenterAction) -> bool {
    match action {
        CenterAction::TogglePauseFullscreen => ap.pause_on_fullscreen = !ap.pause_on_fullscreen,
        CenterAction::TogglePauseCovered => {
            ap.pause_on_covered_desktop = !ap.pause_on_covered_desktop;
        }
        CenterAction::TogglePauseBattery => ap.pause_on_battery_saver = !ap.pause_on_battery_saver,
        CenterAction::TogglePauseLocked => {
            ap.pause_on_screen_off_or_locked = !ap.pause_on_screen_off_or_locked;
        }
        CenterAction::TogglePauseRemote => ap.pause_on_remote_session = !ap.pause_on_remote_session,
        CenterAction::TogglePauseIdle => ap.pause_on_user_idle = !ap.pause_on_user_idle,
        _ => return false,
    }
    true
}
