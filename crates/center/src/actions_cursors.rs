//! Control Center custom cursor action handlers (`M2.3`).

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
        CenterAction::ToggleCursorsEnabled => {
            state.config.cursors.enabled = !state.config.cursors.enabled;
        }
        CenterAction::SelectCursorPack(pack_id) => {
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
        CenterAction::ExportCursorPack => {
            let resp = send_checked(
                bridge,
                IpcRequest::ExportCursorPack {
                    dest_dir: String::new(),
                },
            )?;
            if let IpcResponse::CursorPackExported { path } = resp {
                state.status_banner = Some(path);
            }
            state.refresh_from_host(bridge)?;
            return Ok(true);
        }
        CenterAction::RestoreDefaultCursors => {
            let _ = send_checked(bridge, IpcRequest::RestoreDefaultCursors)?;
            state.refresh_from_host(bridge)?;
            return Ok(true);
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
