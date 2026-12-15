//! Coordinator batch application, watch rescanning, persistence flushing, and layout sync for `--host`.

use std::time::Duration;

use deskr_core::{SnapConfig, WorkspaceState, resolve_topology_placements};
use deskr_features::portal_inbox::PortalInboxCoordinator;
use deskr_ipc::{IpcEnvelope, encode_wire_frame};
use deskr_platform::{IpcServer, PlatformError};

use crate::HostError;
pub(crate) use crate::icon_safety::reconcile_desktop_icon_safety;
use crate::ipc_dispatch::HostRuntimeContext;
use crate::lifecycle_handlers::{HostLifecycleState, LifecycleSurfaceAdapter};

pub(crate) fn flush_pending_ipc_events(ctx: &mut HostRuntimeContext, server: &mut dyn IpcServer) {
    for ev in ctx.pending_events.drain(..) {
        if let Ok(encoded) = encode_wire_frame(&IpcEnvelope::event(ev)) {
            let _ = server.broadcast_event_frame(encoded);
        }
    }
}

pub(crate) fn apply_coordinator_batches(
    ctx: &mut HostRuntimeContext,
    adapter: &mut dyn LifecycleSurfaceAdapter,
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
            if !report.invalidated_icons.is_empty() {
                adapter.invalidate_icons(&report);
            }
            if report.changed || report.desktop_changed {
                ctx.layout_dirty = true;
            }
        }
    }
    Ok(())
}

fn should_watch_desktop_for_overlay(
    ctx: &HostRuntimeContext,
    adapter: &dyn LifecycleSurfaceAdapter,
) -> bool {
    !ctx.safe_mode
        && ctx.config.general.hide_desktop_icons
        && ctx.config.general.unboxed_icons_stay_visible
        && (adapter.has_boxed_desktop_items(ctx.doc.state())
            || crate::icon_safety::should_keep_overlay_latched(ctx))
}

fn rescan_coordinator(
    ctx: &mut HostRuntimeContext,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    coord: &mut PortalInboxCoordinator,
    now_mono: Duration,
    now_epoch_secs: u64,
) {
    if ctx.safe_mode {
        return;
    }
    let watch_desktop = should_watch_desktop_for_overlay(ctx, adapter);
    let _ = coord.sync_watches_with_desktop(&ctx.doc, &ctx.config.boxes, watch_desktop);
    if let Ok(report) = coord.reconcile_initial(
        &mut ctx.doc,
        &ctx.config.boxes,
        Some(&mut ctx.persistence),
        now_mono,
        now_epoch_secs,
    ) {
        if !report.invalidated_icons.is_empty() {
            adapter.invalidate_icons(&report);
        }
        if report.changed {
            ctx.layout_dirty = true;
        }
    }
}

pub(crate) fn flush_and_sync_state(
    ctx: &mut HostRuntimeContext,
    lifecycle: &mut HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    mut coordinator: Option<&mut PortalInboxCoordinator>,
    snap_cfg: &SnapConfig,
    now_mono: Duration,
    now_epoch_secs: u64,
) {
    flush_persistence_and_icons(ctx, lifecycle, adapter, now_mono, now_epoch_secs);
    if let Some(dl) = ctx.themes.config_flush_deadline_mono
        && now_mono >= dl
    {
        ctx.themes.config_flush_deadline_mono = None;
        let _ = crate::autostart_sync::persist_config_atomic(&ctx.config, &ctx.paths.config_toml);
    }

    if lifecycle.rescan_requested || ctx.rescan_requested {
        lifecycle.rescan_requested = false;
        ctx.rescan_requested = false;
        if let Some(coord) = coordinator.as_deref_mut() {
            rescan_coordinator(ctx, adapter, coord, now_mono, now_epoch_secs);
        }
    }

    if ctx.layout_dirty {
        ctx.layout_dirty = false;
        sync_dirty_layout(ctx, lifecycle, adapter, coordinator, snap_cfg);
    }
}

fn sync_dirty_layout(
    ctx: &mut HostRuntimeContext,
    lifecycle: &mut HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    coordinator: Option<&mut PortalInboxCoordinator>,
    snap_cfg: &SnapConfig,
) {
    adapter.set_safe_mode(ctx.safe_mode);
    let watch_desktop = should_watch_desktop_for_overlay(ctx, adapter);
    if !ctx.safe_mode
        && let Some(coord) = coordinator
    {
        let _ = coord.sync_watches_with_desktop(&ctx.doc, &ctx.config.boxes, watch_desktop);
    }
    if lifecycle.monitors.is_empty()
        && let Ok(mons) = adapter.enumerate_monitors()
    {
        lifecycle.monitors = mons;
    }
    if lifecycle.hierarchy.is_none()
        && let Ok(h) = adapter.detect_hierarchy()
    {
        lifecycle.hierarchy = Some(h);
    }
    lifecycle.active_placements =
        deskr_core::resolve_topology_placements(ctx.doc.state(), &lifecycle.monitors, snap_cfg);
    let keep_overlay = watch_desktop
        || (ctx.desktop_icons_hidden
            && !ctx.safe_mode
            && ctx.config.general.unboxed_icons_stay_visible);
    if let Some(ref h) = lifecycle.hierarchy {
        let _ = adapter.sync_box_windows(
            h.desktop_root_hwnd,
            ctx.doc.state(),
            &lifecycle.active_placements,
            &lifecycle.monitors,
            keep_overlay,
        );
    }
    adapter.sync_placements_only(&lifecycle.active_placements, &lifecycle.monitors);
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
    } else if !adapter.is_box_drag_active()
        && ctx.persistence.is_dirty()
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

/// Completes any pending `TaskbarCreated` Explorer-settle retry once `SHELLDLL_DefView` appears.
pub fn poll_taskbar_settle(
    state: &mut HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    workspace: &WorkspaceState,
    snap_cfg: &SnapConfig,
    hide_icons_enabled: bool,
    safe_mode: bool,
    now_mono_ms: u64,
) {
    let Some(deadline_ms) = state.taskbar_retry_deadline_mono_ms else {
        return;
    };
    if now_mono_ms > deadline_ms {
        state.taskbar_retry_deadline_mono_ms = None;
        return;
    }
    if try_complete_taskbar_recovery(
        state,
        adapter,
        workspace,
        snap_cfg,
        hide_icons_enabled,
        safe_mode,
    ) {
        state.taskbar_retry_deadline_mono_ms = None;
    }
}

pub(crate) fn handle_taskbar_created(
    state: &mut HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    workspace: &WorkspaceState,
    snap_cfg: &SnapConfig,
    hide_icons_enabled: bool,
    safe_mode: bool,
) -> Result<(), PlatformError> {
    state.taskbar_recoveries = state.taskbar_recoveries.saturating_add(1);
    adapter.on_taskbar_created_tray();
    if !try_complete_taskbar_recovery(
        state,
        adapter,
        workspace,
        snap_cfg,
        hide_icons_enabled,
        safe_mode,
    ) {
        state.taskbar_retry_deadline_mono_ms = Some(u64::MAX);
    }
    state.rescan_requested = true;
    Ok(())
}

fn try_complete_taskbar_recovery(
    state: &mut HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    workspace: &WorkspaceState,
    snap_cfg: &SnapConfig,
    hide_icons_enabled: bool,
    safe_mode: bool,
) -> bool {
    let Ok(hierarchy) = adapter.detect_hierarchy() else {
        return false;
    };
    if let Ok(monitors) = adapter.enumerate_monitors() {
        state.monitors = monitors;
    }
    state.active_placements = resolve_topology_placements(workspace, &state.monitors, snap_cfg);
    if adapter
        .reattach_or_recreate_boxes(
            hierarchy.desktop_root_hwnd,
            workspace,
            &state.active_placements,
            &state.monitors,
        )
        .is_err()
    {
        return false;
    }
    state.hierarchy = Some(hierarchy.clone());
    if hide_icons_enabled
        && !safe_mode
        && (adapter.has_boxed_desktop_items(workspace) || !workspace.boxes.is_empty())
    {
        if hierarchy.defview_hwnd.is_none() {
            return false;
        }
        // Respect newer manual Explorer "Show desktop icons" OFF changes after restart.
        if let Ok(live) = adapter.desktop_icon_state()
            && (live.registry_hide_icons.unwrap_or(0) != 0 || live.shell_hide_icons)
        {
            return true;
        }
        adapter.prepare_native_desktop_hide();
        let ok = adapter.set_desktop_icons_visible(false).is_ok();
        adapter.on_native_desktop_hidden();
        return ok;
    }
    true
}
