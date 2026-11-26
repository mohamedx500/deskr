//! Zero-polling event-driven `--host` loop integrating IPC, filesystem batches, lifecycle, and flush deadlines.

use std::time::{Duration, Instant};

use deskr_core::SnapConfig;
use deskr_features::portal_inbox::PortalInboxCoordinator;
use deskr_platform::{
    CrashHistoryStore, DesktopHost, DesktopLifecycleEvent, IpcServer, JournalStore,
};

use crate::HostError;
use crate::ipc_dispatch::{HostRuntimeContext, dispatch_pending_ipc};
use crate::lifecycle_handlers::{
    HostLifecycleState, LifecycleSurfaceAdapter, handle_lifecycle_event, poll_taskbar_settle,
};

/// Frame-pacing hint returned by [`LifecycleSurfaceAdapter::step_frame_and_render`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameWaitHint {
    /// True when at least one spring or tween is actively animating.
    pub anim_active: bool,
    /// Earliest pending cursor-away fade deadline in milliseconds from now.
    pub next_deadline_ms: Option<u32>,
    /// Active display refresh rate in Hz (`60..=240`).
    pub refresh_hz: u32,
}

/// Platform message/wait driver abstracting Win32 `MsgWaitForMultipleObjectsEx` for `--host`.
pub trait HostLoopDriver {
    /// Pumps any queued OS window messages without blocking.
    fn pump_messages(&mut self);

    /// Drains pending desktop/session lifecycle events without blocking.
    fn drain_lifecycle_events(&mut self) -> Vec<DesktopLifecycleEvent>;

    /// Waits at `0.0%` idle CPU until OS messages, wakeup event, or `timeout_ms` elapses.
    fn wait_for_events(&mut self, timeout_ms: Option<u32>) -> Result<(), HostError>;
}

/// Executes one iteration of `--host` event processing and returns `true` if shutdown was requested.
#[allow(clippy::too_many_arguments)]
pub fn step_host_once(
    ctx: &mut HostRuntimeContext,
    lifecycle: &mut HostLifecycleState,
    driver: &mut dyn HostLoopDriver,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    server: &mut dyn IpcServer,
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    journal: &mut deskr_core::StateJournal,
    crash_store: &dyn CrashHistoryStore,
    mut coordinator: Option<&mut PortalInboxCoordinator>,
    snap_cfg: &SnapConfig,
    mono_start: Instant,
    now_epoch_secs: u64,
) -> Result<bool, HostError> {
    driver.pump_messages();
    let now_mono = mono_start.elapsed();
    pump_inputs_and_drops(
        ctx,
        lifecycle,
        adapter,
        host,
        journal_store,
        journal,
        crash_store,
        now_mono,
        now_epoch_secs,
    );
    dispatch_pending_ipc(
        ctx,
        server,
        host,
        journal_store,
        journal,
        crash_store,
        now_mono,
        now_epoch_secs,
    );
    apply_coordinator_batches(ctx, coordinator.as_deref_mut(), now_mono, now_epoch_secs)?;
    process_lifecycle_batch(ctx, lifecycle, driver, adapter, snap_cfg, now_mono)?;
    flush_and_sync_state(
        ctx,
        lifecycle,
        adapter,
        coordinator,
        snap_cfg,
        now_mono,
        now_epoch_secs,
    );
    ctx.frame_wait_hint = adapter.step_frame_and_render(
        &ctx.doc,
        &ctx.config,
        &ctx.motion,
        ctx.boxes_visible,
        now_mono,
    );
    Ok(ctx.shutdown_requested)
}

#[allow(clippy::too_many_arguments)]
fn pump_inputs_and_drops(
    ctx: &mut HostRuntimeContext,
    lifecycle: &HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    journal: &mut deskr_core::StateJournal,
    crash_store: &dyn CrashHistoryStore,
    now_mono: Duration,
    now_epoch_secs: u64,
) {
    if adapter.process_inputs_and_drops(
        &mut ctx.doc,
        &mut ctx.config,
        &ctx.motion,
        &mut ctx.persistence,
        &mut ctx.boxes_visible,
        &mut ctx.layout_dirty,
        &mut ctx.shutdown_requested,
        &lifecycle.monitors,
        now_mono,
        now_epoch_secs,
    ) {
        let _ = crate::ipc_dispatch::handle_ipc_request(
            ctx,
            deskr_ipc::IpcRequest::RestoreDefaults,
            host,
            journal_store,
            journal,
            crash_store,
            now_mono,
            now_epoch_secs,
        );
    }
}

fn process_lifecycle_batch(
    ctx: &mut HostRuntimeContext,
    lifecycle: &mut HostLifecycleState,
    driver: &mut dyn HostLoopDriver,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    snap_cfg: &SnapConfig,
    now_mono: Duration,
) -> Result<(), HostError> {
    for ev in driver.drain_lifecycle_events() {
        handle_lifecycle_event(
            lifecycle,
            ev,
            adapter,
            ctx.doc.state(),
            snap_cfg,
            ctx.config.general.hide_desktop_icons,
            ctx.safe_mode,
        )?;
    }
    if lifecycle.shutdown_requested {
        ctx.shutdown_requested = true;
    }
    let now_mono_ms = u64::try_from(now_mono.as_millis()).unwrap_or(u64::MAX);
    if lifecycle.taskbar_retry_deadline_mono_ms == Some(u64::MAX) {
        lifecycle.taskbar_retry_deadline_mono_ms = Some(now_mono_ms.saturating_add(3000));
    }
    poll_taskbar_settle(
        lifecycle,
        adapter,
        ctx.doc.state(),
        snap_cfg,
        ctx.config.general.hide_desktop_icons,
        ctx.safe_mode,
        now_mono_ms,
    );
    Ok(())
}

fn apply_coordinator_batches(
    ctx: &mut HostRuntimeContext,
    coordinator: Option<&mut PortalInboxCoordinator>,
    now_mono: Duration,
    now_epoch_secs: u64,
) -> Result<(), HostError> {
    if let Some(coord) = coordinator {
        let batches = coord.poll_batches();
        if !batches.is_empty() {
            let report = coord.apply_batches(
                &batches,
                &mut ctx.doc,
                &ctx.config.boxes,
                Some(&mut ctx.persistence),
                now_mono,
                now_epoch_secs,
            )?;
            if report.changed {
                ctx.layout_dirty = true;
            }
        }
    }
    Ok(())
}

fn flush_and_sync_state(
    ctx: &mut HostRuntimeContext,
    lifecycle: &mut HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    coordinator: Option<&mut PortalInboxCoordinator>,
    snap_cfg: &SnapConfig,
    now_mono: Duration,
    now_epoch_secs: u64,
) {
    flush_persistence_and_icons(ctx, lifecycle, adapter, now_mono, now_epoch_secs);

    if lifecycle.rescan_requested {
        lifecycle.rescan_requested = false;
        if let Some(coord) = coordinator {
            let _ = coord.reconcile_initial(
                &mut ctx.doc,
                &ctx.config.boxes,
                Some(&mut ctx.persistence),
                now_mono,
                now_epoch_secs,
            );
        }
    }

    if ctx.layout_dirty {
        ctx.layout_dirty = false;
        lifecycle.active_placements =
            deskr_core::resolve_topology_placements(ctx.doc.state(), &lifecycle.monitors, snap_cfg);
        if let Some(ref h) = lifecycle.hierarchy {
            let unboxed_enabled = ctx.config.general.hide_desktop_icons
                && ctx.config.general.unboxed_icons_stay_visible
                && !ctx.safe_mode;
            let _ = adapter.sync_box_windows(
                h.desktop_root_hwnd,
                ctx.doc.state(),
                &lifecycle.active_placements,
                &lifecycle.monitors,
                unboxed_enabled,
            );
        }
        adapter.sync_placements_only(&lifecycle.active_placements, &lifecycle.monitors);
    }
}

fn flush_persistence_and_icons(
    ctx: &mut HostRuntimeContext,
    lifecycle: &mut HostLifecycleState,
    adapter: &dyn LifecycleSurfaceAdapter,
    now_mono: Duration,
    now_epoch_secs: u64,
) {
    let flushed = if lifecycle.flush_requested {
        lifecycle.flush_requested = false;
        if ctx.persistence.is_dirty()
            && let Some(ref store) = ctx.store
        {
            ctx.persistence.flush_now(now_mono, store, &ctx.doc).is_ok()
        } else {
            false
        }
    } else if ctx.persistence.is_dirty()
        && let Some(ref store) = ctx.store
    {
        ctx.persistence
            .poll_flush(now_mono, store, &ctx.doc)
            .unwrap_or(false)
    } else {
        false
    };
    if flushed && let Some(ref store) = ctx.store {
        adapter.sync_icon_index(store, now_epoch_secs);
    }
}

/// Runs the zero-idle-CPU `--host` event loop until `ctx.shutdown_requested` becomes `true`.
#[allow(clippy::too_many_arguments)]
pub fn run_host_event_loop(
    ctx: &mut HostRuntimeContext,
    lifecycle: &mut HostLifecycleState,
    driver: &mut dyn HostLoopDriver,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    server: &mut dyn IpcServer,
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    journal: &mut deskr_core::StateJournal,
    crash_store: &dyn CrashHistoryStore,
    mut coordinator: Option<&mut PortalInboxCoordinator>,
    snap_cfg: &SnapConfig,
) -> Result<(), HostError> {
    let mono_start = Instant::now();
    loop {
        let now_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let done = step_host_once(
            ctx,
            lifecycle,
            driver,
            adapter,
            server,
            host,
            journal_store,
            journal,
            crash_store,
            coordinator.as_deref_mut(),
            snap_cfg,
            mono_start,
            now_epoch,
        )?;
        if done {
            break;
        }
        let timeout = next_wait_timeout_ms(ctx, lifecycle);
        driver.wait_for_events(timeout)?;
    }

    if ctx.persistence.is_dirty()
        && let Some(ref store) = ctx.store
    {
        let _ = ctx
            .persistence
            .flush_now(mono_start.elapsed(), store, &ctx.doc);
    }
    Ok(())
}

pub(crate) fn next_wait_timeout_ms(
    ctx: &HostRuntimeContext,
    lifecycle: &HostLifecycleState,
) -> Option<u32> {
    if ctx.frame_wait_hint.anim_active {
        let hz = ctx.frame_wait_hint.refresh_hz.clamp(60, 240);
        return Some((1000 / hz).max(4));
    }
    if lifecycle.taskbar_retry_deadline_mono_ms.is_some() {
        return Some(100);
    }
    let dirty_ms = ctx.persistence.is_dirty().then(|| {
        u32::try_from(ctx.persistence.min_interval().as_millis())
            .unwrap_or(10_000)
            .max(100)
    });
    match (ctx.frame_wait_hint.next_deadline_ms, dirty_ms) {
        (Some(dl), Some(p)) => Some(dl.max(1).min(p)),
        (Some(dl), None) => Some(dl.max(1)),
        (None, Some(p)) => Some(p),
        (None, None) => {
            // Zero active animations, deadlines, or dirty writes -> wait INFINITE (0 idle wakeups/s!).
            let _ = Duration::ZERO;
            None
        }
    }
}
