//! Host-side single-process `WidgetHost` synchronization and IPC handlers (`M3`).

use std::path::Path;
use std::time::Duration;

use deskr_core::world_clock_hm_from_unix;
use deskr_features::widget_host::{PomodoroControlOp, WidgetHost, import_ics_into_widget};
use deskr_ipc::{
    IpcErrorCode, IpcEvent, IpcRequest, IpcResponse, PomodoroIpcAction, WidgetStatusInfo,
};

use crate::autostart_sync::persist_config_atomic;
use crate::ipc_dispatch::{HostRuntimeContext, err_resp};
use crate::lifecycle_handlers::{HostLifecycleState, LifecycleSurfaceAdapter};

/// Resident single-process widget host state owned on `--host`'s UI thread (`M3`).
#[derive(Default)]
pub struct HostWidgetRuntime {
    /// Pure `Feature` state machine (`0` overhead when disabled).
    pub engine: WidgetHost,
    /// Set when widget config, Pomodoro control, or `.ics` import requires surface sync.
    pub dirty: bool,
    /// Next event-driven deadline in ms (`None` when disabled/paused; minute-aligned for Clock).
    pub next_deadline_ms: Option<u32>,
}

/// Synchronizes `WidgetHost`, advances active Pomodoro timers, and computes the next wakeup deadline.
pub(crate) fn sync_host_widgets(
    ctx: &mut HostRuntimeContext,
    lifecycle: &HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    now_mono: Duration,
    now_epoch_secs: u64,
) {
    let wall_time = ctx
        .wallpaper
        .manager
        .as_ref()
        .map(|m| m.local_wall_time())
        .unwrap_or_else(|| world_clock_hm_from_unix(now_epoch_secs, 0));
    let paused = lifecycle.suspended || lifecycle.session_locked || lifecycle.in_secure_desktop;
    let ticked = ctx.widgets.engine.sync_and_tick(
        &mut ctx.config.widgets,
        ctx.safe_mode,
        paused,
        now_mono,
        wall_time,
    );
    if ticked || ctx.widgets.dirty {
        ctx.widgets.dirty = false;
        adapter.on_widgets_changed();
    }
    ctx.widgets.next_deadline_ms = ctx.widgets.engine.next_deadline_ms(wall_time);
}

/// Builds `IpcResponse::WidgetStatus` from `ctx`.
#[must_use]
pub(crate) fn widget_status_response(ctx: &HostRuntimeContext) -> IpcResponse {
    let rc = ctx.widgets.engine.provider_ref_counts();
    let running_pomodoros = ctx
        .config
        .widgets
        .instances
        .iter()
        .filter(|w| ctx.widgets.engine.is_pomodoro_running(w.id))
        .map(|w| w.id)
        .collect();
    let active_count = if ctx.config.widgets.enabled && !ctx.safe_mode {
        ctx.config
            .widgets
            .instances
            .iter()
            .filter(|w| w.enabled)
            .count()
    } else {
        0
    };
    IpcResponse::WidgetStatus(WidgetStatusInfo {
        enabled: ctx.config.widgets.enabled && !ctx.safe_mode,
        active_count,
        running_pomodoros,
        provider_minute_refs: rc.wall_clock_minute,
        provider_second_refs: rc.wall_clock_second,
    })
}

/// Handles widget-specific [`IpcRequest`]s (`None` if unrelated).
pub(crate) fn try_handle_widget_ipc(
    ctx: &mut HostRuntimeContext,
    req: &IpcRequest,
    now_mono: Duration,
) -> Option<IpcResponse> {
    match req {
        IpcRequest::GetWidgetStatus => Some(widget_status_response(ctx)),
        IpcRequest::AddWidget { kind } => {
            let mon = ctx
                .doc
                .state()
                .default_layouts
                .values()
                .next()
                .map_or("PRIMARY", |p| p.monitor_id.as_str())
                .to_owned();
            let _ = ctx.config.widgets.add_widget(*kind, &mon);
            Some(persist_widget_mutation(ctx))
        }
        IpcRequest::RemoveWidget { widget_id } => {
            ctx.config.widgets.instances.retain(|w| w.id != *widget_id);
            if ctx.config.widgets.instances.is_empty() {
                ctx.config.widgets.enabled = false;
            }
            Some(persist_widget_mutation(ctx))
        }
        IpcRequest::PomodoroControl { widget_id, action } => {
            let op = match action {
                PomodoroIpcAction::ToggleRun => PomodoroControlOp::ToggleRun,
                PomodoroIpcAction::Reset => PomodoroControlOp::Reset,
                PomodoroIpcAction::SkipPhase => PomodoroControlOp::SkipPhase,
            };
            if !ctx.widgets.engine.control_pomodoro(
                &mut ctx.config.widgets,
                *widget_id,
                op,
                now_mono,
            ) {
                return Some(err_resp(
                    IpcErrorCode::NotFound,
                    "pomodoro widget not found",
                ));
            }
            Some(persist_widget_mutation(ctx))
        }
        IpcRequest::ImportCalendarIcs { widget_id, path } => {
            match import_ics_into_widget(&mut ctx.config.widgets, *widget_id, Path::new(path)) {
                Ok(_) => Some(persist_widget_mutation(ctx)),
                Err(e) => Some(err_resp(IpcErrorCode::Validation, &e.to_string())),
            }
        }
        _ => None,
    }
}

fn persist_widget_mutation(ctx: &mut HostRuntimeContext) -> IpcResponse {
    if let Err(e) = persist_config_atomic(&ctx.config, &ctx.paths.config_toml) {
        return err_resp(IpcErrorCode::Internal, &e);
    }
    ctx.widgets.dirty = true;
    ctx.layout_dirty = true;
    ctx.pending_events.push(IpcEvent::ConfigReloaded {
        locale_changed: false,
    });
    widget_status_response(ctx)
}

#[cfg(test)]
#[path = "widget_sync_tests.rs"]
mod tests;
