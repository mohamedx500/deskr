//! Control Center action handlers for the 4 v1.0 core widgets (`M3`).

use deskr_core::WidgetId;
use deskr_ipc::{IpcRequest, IpcResponse};

use crate::CenterError;
use crate::actions::send_checked;
use crate::bridge::CenterPlatformBridge;
use crate::state::{CenterAction, CenterState};

pub(crate) fn apply_widget_action(
    state: &mut CenterState,
    action: CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<bool, CenterError> {
    if let Some(handled) = dispatch_direct_widget_rpc(state, &action, bridge)? {
        return Ok(handled);
    }
    match action {
        CenterAction::ToggleWidgetsEnabled => {
            state.config.widgets.enabled = !state.config.widgets.enabled;
            if state.config.widgets.enabled && state.config.widgets.instances.is_empty() {
                state.config.widgets.ensure_default_four("PRIMARY");
            }
        }
        CenterAction::SeedDefaultWidgets => {
            state.config.widgets.ensure_default_four("PRIMARY");
        }
        other => {
            if !mutate_widget_instance(state, other) {
                return Ok(false);
            }
        }
    }
    let _ = send_checked(
        bridge,
        IpcRequest::UpdateConfig(Box::new(state.config.clone())),
    )?;
    state.refresh_from_host(bridge)?;
    Ok(true)
}

fn dispatch_direct_widget_rpc(
    state: &mut CenterState,
    action: &CenterAction,
    bridge: &mut dyn CenterPlatformBridge,
) -> Result<Option<bool>, CenterError> {
    match action {
        CenterAction::PreviewWidgetKind(kind) => {
            state.preview_widget_kind = *kind;
            Ok(Some(true))
        }
        CenterAction::SelectWidget(wid) => {
            state.selected_widget_id = Some(*wid);
            Ok(Some(true))
        }
        CenterAction::AddWidget(kind) => {
            let resp = send_checked(bridge, IpcRequest::AddWidget { kind: *kind })?;
            if let IpcResponse::WidgetStatus(ws) = resp {
                state.widget_status = Some(ws);
            }
            state.refresh_from_host(bridge)?;
            state.selected_widget_id = state.config.widgets.instances.last().map(|w| w.id);
            Ok(Some(true))
        }
        CenterAction::RemoveWidget(widget_id) => {
            let _ = send_checked(
                bridge,
                IpcRequest::RemoveWidget {
                    widget_id: *widget_id,
                },
            )?;
            state.refresh_from_host(bridge)?;
            Ok(Some(true))
        }
        CenterAction::PomodoroControl(widget_id, act) => {
            let req = IpcRequest::PomodoroControl {
                widget_id: *widget_id,
                action: *act,
            };
            let _ = send_checked(bridge, req)?;
            state.refresh_from_host(bridge)?;
            Ok(Some(true))
        }
        CenterAction::ImportWidgetIcs(widget_id) => {
            if let Some(path) = bridge.pick_ics_file() {
                let req = IpcRequest::ImportCalendarIcs {
                    widget_id: *widget_id,
                    path,
                };
                let _ = send_checked(bridge, req)?;
                state.refresh_from_host(bridge)?;
            }
            Ok(Some(true))
        }
        _ => Ok(None),
    }
}

fn mutate_widget_instance(state: &mut CenterState, action: CenterAction) -> bool {
    match action {
        CenterAction::ToggleWidgetPinned(id) => with_inst(state, id, |w| w.pinned = !w.pinned),
        CenterAction::CycleWidgetOpacity(id) => with_inst(state, id, |w| {
            w.opacity = if w.opacity < 0.65 {
                0.75
            } else if w.opacity < 0.85 {
                0.90
            } else if w.opacity < 0.96 {
                1.0
            } else {
                0.55
            };
        }),
        CenterAction::SetClockSkin(id, skin) => with_inst(state, id, |w| w.clock.skin = skin),
        CenterAction::ToggleClock24h(id) => {
            with_inst(state, id, |w| w.clock.use_24h = !w.clock.use_24h)
        }
        CenterAction::ToggleClockSeconds(id) => {
            with_inst(state, id, |w| w.clock.show_seconds = !w.clock.show_seconds)
        }
        CenterAction::ToggleClockArabicDigits(id) => with_inst(state, id, |w| {
            w.clock.arabic_indic_digits = !w.clock.arabic_indic_digits
        }),
        CenterAction::CycleWidgetNotePreset(id) => with_inst(state, id, |w| {
            w.notes.body = if w.notes.body.contains("Sprint") {
                "- Review inbox items\n- Prepare release checklist".to_owned()
            } else {
                "- Sprint focus block\n- Check calendar agenda".to_owned()
            };
        }),
        CenterAction::ClearWidgetNote(id) => with_inst(state, id, |w| w.notes.body.clear()),
        CenterAction::CyclePomodoroDuration(id) => with_inst(state, id, |w| {
            if w.pomodoro.focus_mins == 25 {
                w.pomodoro.focus_mins = 50;
                w.pomodoro.break_mins = 10;
                w.pomodoro.remaining_secs = 50 * 60;
            } else {
                w.pomodoro.focus_mins = 25;
                w.pomodoro.break_mins = 5;
                w.pomodoro.remaining_secs = 25 * 60;
            }
        }),
        _ => false,
    }
}

fn with_inst(
    state: &mut CenterState,
    id: WidgetId,
    f: impl FnOnce(&mut deskr_core::WidgetInstance),
) -> bool {
    if let Some(inst) = state
        .config
        .widgets
        .instances
        .iter_mut()
        .find(|w| w.id == id)
    {
        f(inst);
        true
    } else {
        false
    }
}
