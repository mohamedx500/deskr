//! Zero-polling event-driven `--host` loop integrating IPC, filesystem batches, lifecycle, and flush deadlines.

use std::time::{Duration, Instant};

use deskr_core::SnapConfig;
use deskr_features::portal_inbox::PortalInboxCoordinator;
use deskr_platform::{
    CrashHistoryStore, DesktopHost, DesktopLifecycleEvent, IpcServer, JournalStore,
};

use crate::HostError;
use crate::cursor_sync::sync_host_cursors;
use crate::event_loop_sync::{apply_coordinator_batches, flush_and_sync_state};
use crate::ipc_dispatch::{HostRuntimeContext, dispatch_pending_ipc};
use crate::lifecycle_handlers::{
    HostLifecycleState, LifecycleSurfaceAdapter, handle_lifecycle_event, poll_taskbar_settle,
};
use crate::theme_sync::sync_host_personalization;
use crate::wallpaper_sync::sync_host_wallpaper;
use crate::widget_sync::sync_host_widgets;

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

    /// Arms or disarms zero-hook `UserIdle` RawInput wakeup strictly while paused on `UserIdle`.
    fn set_user_idle_input_wakeup(&mut self, _armed: bool) {}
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
    process_inputs_and_ipc(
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
        now_mono,
        now_epoch_secs,
    )?;
    flush_and_sync_state(
        ctx,
        lifecycle,
        adapter,
        coordinator,
        snap_cfg,
        now_mono,
        now_epoch_secs,
    );
    sync_host_features(
        ctx,
        lifecycle,
        driver,
        adapter,
        journal_store,
        journal,
        now_mono,
        now_epoch_secs,
    );
    crate::event_loop_sync::flush_pending_ipc_events(ctx, server);
    Ok(ctx.shutdown_requested)
}

#[allow(clippy::too_many_arguments)]
fn sync_host_features(
    ctx: &mut HostRuntimeContext,
    lifecycle: &HostLifecycleState,
    driver: &mut dyn HostLoopDriver,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    journal_store: &dyn JournalStore,
    journal: &mut deskr_core::StateJournal,
    now_mono: Duration,
    now_epoch_secs: u64,
) {
    // Dispatch XAML Taskbar/Start styling FIRST (non-blocking worker enqueue, ~0.02 ms) so shell
    // visual updates render immediately in parallel with wallpaper/cursor/accent sync.
    crate::theme_sync::sync_host_xaml_styler(ctx, adapter, now_mono);
    sync_host_personalization(ctx, journal_store, journal);
    sync_host_wallpaper(
        ctx,
        lifecycle,
        adapter,
        journal_store,
        journal,
        now_mono,
        false,
    );
    let paused_idle = ctx.wallpaper.engine.pause_reason()
        == Some(deskr_features::wallpaper_engine::WallpaperPauseReason::UserIdle);
    driver.set_user_idle_input_wakeup(paused_idle);
    sync_host_cursors(
        ctx,
        ctx.config.appearance.custom_accent_rgb,
        journal_store,
        journal,
    );
    sync_host_widgets(ctx, lifecycle, adapter, now_mono, now_epoch_secs);
    let root = lifecycle.hierarchy.as_ref().map(|h| h.desktop_root_hwnd);
    adapter.step_and_render_widgets(
        &ctx.config,
        &ctx.widgets.engine,
        root,
        &lifecycle.monitors,
        ctx.boxes_visible,
        now_epoch_secs,
    );
    ctx.frame_wait_hint = adapter.step_frame_and_render(
        &ctx.doc,
        &ctx.config,
        &ctx.motion,
        ctx.boxes_visible,
        now_mono,
    );
    crate::event_loop_sync::reconcile_desktop_icon_safety(ctx, adapter, journal_store, journal);
}

#[allow(clippy::too_many_arguments)]
fn process_inputs_and_ipc(
    ctx: &mut HostRuntimeContext,
    lifecycle: &mut HostLifecycleState,
    driver: &mut dyn HostLoopDriver,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    server: &mut dyn IpcServer,
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    journal: &mut deskr_core::StateJournal,
    crash_store: &dyn CrashHistoryStore,
    coordinator: Option<&mut PortalInboxCoordinator>,
    snap_cfg: &SnapConfig,
    now_mono: Duration,
    now_epoch_secs: u64,
) -> Result<(), HostError> {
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
    // Refresh live worker snapshot before IPC so GetDiagnostics never returns stale attach state.
    crate::theme_sync::sync_host_xaml_styler(ctx, adapter, now_mono);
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
    apply_coordinator_batches(ctx, adapter, coordinator, now_mono, now_epoch_secs)?;
    process_lifecycle_batch(ctx, lifecycle, driver, adapter, snap_cfg, now_mono)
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
    let g = &ctx.config.general;
    let prev_dedup = (g.hide_desktop_icons, g.unboxed_icons_stay_visible);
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
    let g = &ctx.config.general;
    if (g.hide_desktop_icons, g.unboxed_icons_stay_visible) != prev_dedup {
        let _ = crate::autostart_sync::persist_config_atomic(&ctx.config, &ctx.paths.config_toml);
        ctx.pending_events
            .push(deskr_ipc::IpcEvent::ConfigReloaded {
                locale_changed: false,
            });
    }
    if adapter.take_workspace_changed() {
        ctx.pending_events
            .push(deskr_ipc::IpcEvent::WorkspaceChanged);
    }
    if adapter.process_widget_inputs(
        &mut ctx.config,
        &mut ctx.widgets.engine,
        &lifecycle.monitors,
        now_mono,
    ) {
        let _ = crate::autostart_sync::persist_config_atomic(&ctx.config, &ctx.paths.config_toml);
        ctx.widgets.dirty = true;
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
    let events = driver.drain_lifecycle_events();
    if !events.is_empty() {
        ctx.wallpaper.dirty = true;
    }
    for ev in events {
        if matches!(
            ev,
            DesktopLifecycleEvent::ForegroundOrMinimizeEnded
                | DesktopLifecycleEvent::DesktopSwitched { .. }
        ) && ctx.config.cursors.enabled
            && !ctx.config.cursors.per_app_profiles.is_empty()
        {
            ctx.cursors.dirty = true;
        }
        handle_lifecycle_event(
            lifecycle,
            ev,
            adapter,
            ctx.doc.state(),
            snap_cfg,
            ctx.desktop_icons_hidden,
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
        ctx.desktop_icons_hidden,
        ctx.safe_mode,
        now_mono_ms,
    );
    Ok(())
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

    if ctx.themes.config_flush_deadline_mono.take().is_some() {
        let _ = crate::autostart_sync::persist_config_atomic(&ctx.config, &ctx.paths.config_toml);
    }
    if ctx.persistence.is_dirty()
        && let Some(ref store) = ctx.store
    {
        let _ = ctx
            .persistence
            .flush_now(mono_start.elapsed(), store, &ctx.doc);
        let now_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        adapter.sync_icon_index(store, now_epoch);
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
    [
        ctx.frame_wait_hint.next_deadline_ms.map(|d| d.max(1)),
        dirty_ms,
        ctx.themes.config_flush_deadline_mono.map(|_| 300),
        ctx.wallpaper.next_deadline_ms.map(|d| d.max(50)),
        ctx.widgets.next_deadline_ms.map(|d| d.max(50)),
    ]
    .into_iter()
    .flatten()
    .min()
}
