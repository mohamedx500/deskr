//! Control Center `.deskrtheme` and user-mode personalization action handlers (`M2.4`).

use deskr_ipc::{IpcRequest, IpcResponse};

use crate::CenterError;
use crate::actions::send_checked;
use crate::bridge::CenterPlatformBridge;
use crate::state::{CenterAction, CenterState};

pub(crate) fn apply_theme_action(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    match action {
        CenterAction::PreviewTheme(theme_id) => {
            state.preview_theme_id = Some(theme_id);
            Ok(true)
        }
        CenterAction::ApplyPreviewedTheme => {
            let id = state.effective_preview_theme_id().to_owned();
            apply_theme_by_id(state, id, bridge)
        }
        CenterAction::ApplyTheme(theme_id) => apply_theme_by_id(state, theme_id, bridge),
        CenterAction::RevertTheme => {
            let _ = send_checked(bridge, IpcRequest::RevertTheme)?;
            state.refresh_from_host(bridge)?;
            Ok(true)
        }
        CenterAction::ImportThemeBundle => {
            if let Some(path) = bridge.pick_theme_bundle_file() {
                let resp = send_checked(bridge, IpcRequest::ImportThemeBundle { path })?;
                if let IpcResponse::ThemeStatus(ts) = resp
                    && let Some(id) = ts.active_theme_id
                {
                    state.status_banner = Some(id);
                }
                state.refresh_from_host(bridge)?;
            }
            Ok(true)
        }
        CenterAction::ExportThemeBundle => {
            let resp = send_checked(
                bridge,
                IpcRequest::ExportThemeBundle {
                    out_path: String::new(),
                },
            )?;
            if let IpcResponse::ThemeExported { path } = resp {
                state.status_banner = Some(path);
            }
            state.refresh_from_host(bridge)?;
            Ok(true)
        }
        other => apply_personalization_toggle(state, other, bridge),
    }
}

fn apply_theme_by_id(
    state: &mut CenterState,
    theme_id: String,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    state.preview_theme_id = Some(theme_id.clone());
    let _ = send_checked(bridge, IpcRequest::ApplyTheme { theme_id })?;
    state.refresh_from_host(bridge)?;
    Ok(true)
}

fn apply_personalization_toggle(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    let p = &mut state.config.themes.personalization;
    match action {
        CenterAction::TogglePersonalizationEnabled => p.enabled = !p.enabled,
        CenterAction::SetTaskbarAlignment(align) => {
            p.taskbar_alignment = Some(align);
            p.enabled = true;
        }
        CenterAction::ToggleTaskbarAutoHide => {
            p.taskbar_auto_hide = Some(!p.taskbar_auto_hide.unwrap_or(false));
            p.enabled = true;
        }
        CenterAction::ToggleTaskbarTransparency => {
            p.taskbar_transparency = Some(!p.taskbar_transparency.unwrap_or(true));
            p.enabled = true;
        }
        CenterAction::CycleDesktopIconSize => {
            let next = match p.desktop_icon_size_px {
                Some(32) => 48,
                Some(48) => 96,
                _ => 32,
            };
            p.desktop_icon_size_px = Some(next);
            p.enabled = true;
        }
        CenterAction::CycleDesktopIconSpacing => {
            p.desktop_icon_spacing_px = match p.desktop_icon_spacing_px {
                None => Some(75),
                Some(75) => Some(96),
                Some(96) => Some(120),
                _ => None,
            };
            p.enabled = true;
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
