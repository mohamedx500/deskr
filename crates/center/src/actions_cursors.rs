//! Control Center custom cursor action handlers (`M2.3`).

use deskr_core::CursorRole;
use deskr_ipc::{IpcRequest, IpcResponse};

use crate::CenterError;
use crate::actions::send_checked;
use crate::bridge::CenterPlatformBridge;
use crate::state::{CenterAction, CenterState};

pub(crate) fn apply_cursor_action(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    match action {
        CenterAction::PreviewCursorPack(pack_id) => {
            state.preview_cursor_pack = Some(pack_id);
            return Ok(true);
        }
        CenterAction::ApplyPreviewedCursorPack => {
            let chosen = state.effective_preview_cursor_pack().to_owned();
            state.config.cursors.active_pack = chosen.clone();
            state.config.cursors.enabled = true;
            state.preview_cursor_pack = Some(chosen);
        }
        CenterAction::ToggleCursorsEnabled => {
            state.config.cursors.enabled = !state.config.cursors.enabled;
        }
        CenterAction::SelectCursorPack(pack_id) => {
            state.preview_cursor_pack = Some(pack_id.clone());
            state.config.cursors.active_pack = pack_id;
            state.config.cursors.enabled = true;
        }
        CenterAction::SetCursorSize(sz) => {
            state.config.cursors.size_px = sz;
        }
        CenterAction::ToggleCursorRipple => {
            state.config.cursors.click_ripple_enabled = !state.config.cursors.click_ripple_enabled;
        }
        CenterAction::ToggleCursorSpotlight => {
            state.config.cursors.spotlight_enabled = !state.config.cursors.spotlight_enabled;
        }
        other => return apply_pack_or_role_action(state, other, bridge),
    }
    let _ = send_checked(
        bridge,
        IpcRequest::UpdateConfig(Box::new(state.config.clone())),
    )?;
    state.refresh_from_host(bridge)?;
    Ok(true)
}

fn apply_pack_or_role_action(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    match action {
        CenterAction::ImportCursorPack => {
            if let Some(path) = bridge.pick_cursor_pack_folder() {
                if let IpcResponse::CursorStatus(cs) =
                    send_checked(bridge, IpcRequest::ImportCursorPack { path })?
                {
                    state.status_banner = Some(cs.active_pack);
                }
                state.refresh_from_host(bridge)?;
            }
            Ok(true)
        }
        CenterAction::ExportCursorPack => {
            let req = IpcRequest::ExportCursorPack {
                dest_dir: String::new(),
            };
            if let IpcResponse::CursorPackExported { path } = send_checked(bridge, req)? {
                state.status_banner = Some(path);
            }
            state.refresh_from_host(bridge)?;
            Ok(true)
        }
        CenterAction::RestoreDefaultCursors => {
            let _ = send_checked(bridge, IpcRequest::RestoreDefaultCursors)?;
            state.refresh_from_host(bridge)?;
            Ok(true)
        }
        other => apply_role_override_action(state, other, bridge),
    }
}

fn apply_role_override_action(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    match action {
        CenterAction::CycleCursorRole => {
            let idx = CursorRole::ALL
                .iter()
                .position(|&r| r == state.selected_cursor_role)
                .unwrap_or(0);
            state.selected_cursor_role = CursorRole::ALL[(idx + 1) % CursorRole::ALL.len()];
            return Ok(true);
        }
        CenterAction::PickCursorRoleOverride => {
            let Some(path) = bridge.pick_cursor_file() else {
                return Ok(true);
            };
            let key = state.selected_cursor_role.key_name().to_owned();
            state.config.cursors.per_role_overrides.insert(key, path);
        }
        CenterAction::ClearCursorRoleOverride => {
            state
                .config
                .cursors
                .per_role_overrides
                .remove(state.selected_cursor_role.key_name());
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
