//! Control Center wallpaper action handlers (`M2.2`).

use deskr_core::{SlideshowSchedule, WallpaperAutoPausePolicy};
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
    match action {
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
        CenterAction::NextWallpaperSlide => {
            let _ = send_checked(bridge, IpcRequest::NextWallpaperSlide)?;
            state.refresh_from_host(bridge)?;
            return Ok(true);
        }
        CenterAction::ImportPicturesFolder => {
            let _ = send_checked(
                bridge,
                IpcRequest::ImportWallpaperPaths { paths: Vec::new() },
            )?;
            state.refresh_from_host(bridge)?;
            return Ok(true);
        }
        CenterAction::PickWallpaperPaths => {
            return import_and_refresh(state, bridge.pick_wallpaper_files(), bridge);
        }
        CenterAction::DropWallpaperFiles(paths) => {
            let raw: Vec<String> = paths
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            return import_and_refresh(state, raw, bridge);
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

fn import_and_refresh(
    state: &mut CenterState,
    paths: Vec<String>,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    if !paths.is_empty() {
        let resp = send_checked(bridge, IpcRequest::ImportWallpaperPaths { paths })?;
        if let deskr_ipc::IpcResponse::WallpaperStatus(ws) = resp {
            let label = state.catalog().center.wp_candidates;
            state.status_banner = Some(format!("{label}: {}", ws.candidate_count));
        }
        state.refresh_from_host(bridge)?;
    }
    Ok(true)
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
