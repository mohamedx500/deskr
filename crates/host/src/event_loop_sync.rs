//! Coordinator batch application, watch rescanning, persistence flushing, and layout sync for `--host`.

use std::time::Duration;

use deskr_core::{
    IconHideMechanism, SnapConfig, StateJournal, WorkspaceState, resolve_topology_placements,
    should_restore_desktop_icons,
};
use deskr_features::portal_inbox::PortalInboxCoordinator;
use deskr_ipc::{IpcEnvelope, encode_wire_frame};
use deskr_platform::{IpcServer, JournalStore, PlatformError};

use crate::HostError;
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
        && adapter.has_boxed_desktop_items(ctx.doc.state())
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
        if let Some(ref h) = lifecycle.hierarchy {
            let _ = adapter.sync_box_windows(
                h.desktop_root_hwnd,
                ctx.doc.state(),
                &lifecycle.active_placements,
                &lifecycle.monitors,
                watch_desktop,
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
    if hide_icons_enabled && !safe_mode && adapter.has_boxed_desktop_items(workspace) {
        if hierarchy.defview_hwnd.is_none() {
            return false;
        }
        // Respect newer manual Explorer "Show desktop icons" OFF changes after restart.
        if let Ok(live) = adapter.desktop_icon_state()
            && (live.registry_hide_icons.unwrap_or(0) != 0 || live.shell_hide_icons)
        {
            return true;
        }
        return adapter.set_desktop_icons_visible(false).is_ok();
    }
    true
}

/// Ensures native desktop icons are hidden ONLY after replacement Box & unboxed overlay surfaces
/// are live and rendered, and immediately restores original visibility if rendering fails.
pub(crate) fn reconcile_desktop_icon_safety(
    ctx: &mut HostRuntimeContext,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    let overlay_ok =
        !ctx.config.general.unboxed_icons_stay_visible || adapter.has_healthy_unboxed_overlay();
    let surfaces_ready = if ctx.boxes_visible {
        adapter.has_displayed_box_surfaces() && overlay_ok
    } else {
        adapter.has_valid_quick_hide_backdrop()
    };
    let has_boxed_desktop = adapter.has_boxed_desktop_items(ctx.doc.state());
    let allow_hide = !ctx.safe_mode
        && ctx.config.general.hide_desktop_icons
        && has_boxed_desktop
        && surfaces_ready;

    if allow_hide {
        if !ctx.desktop_icons_hidden {
            try_hide_native_icons_write_ahead(ctx, adapter, journal_store, journal);
        } else if adapter.is_native_desktop_visible_fast()
            && let Ok(live) = adapter.desktop_icon_state()
            && (live.defview_visible || live.listview_visible)
            && live.registry_hide_icons.unwrap_or(0) == 0
            && !live.shell_hide_icons
        {
            let _ = adapter.set_desktop_icons_visible(false);
        }
    } else if ctx.desktop_icons_hidden {
        restore_native_icons_if_unmodified(ctx, adapter, journal_store, journal);
    }
}

fn try_hide_native_icons_write_ahead(
    ctx: &mut HostRuntimeContext,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    let orig_vis = journal
        .desktop_icons
        .as_ref()
        .is_none_or(|d| d.original_defview_visible);
    if !orig_vis {
        return;
    }
    if let Ok(live) = adapter.desktop_icon_state()
        && (live.registry_hide_icons.unwrap_or(0) != 0 || live.shell_hide_icons)
    {
        return;
    }
    let _lock = journal_store.acquire_lock();
    let now_secs = current_epoch_secs();
    journal.observed_explorer_pid = adapter.current_explorer_pid();
    if let Some(ref mut d) = journal.desktop_icons {
        d.modified_by_deskr = true;
        d.mechanism = IconHideMechanism::WindowVisibility;
    }
    journal.bump_generation(now_secs);
    let _ = journal_store.save(journal);
    if adapter.set_desktop_icons_visible(false).is_ok() {
        ctx.desktop_icons_hidden = true;
    } else {
        if let Some(ref mut d) = journal.desktop_icons {
            d.modified_by_deskr = false;
            d.mechanism = IconHideMechanism::None;
        }
        journal.bump_generation(now_secs);
        let _ = journal_store.save(journal);
    }
}

fn restore_native_icons_if_unmodified(
    ctx: &mut HostRuntimeContext,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    let _lock = journal_store.acquire_lock();
    let allow_restore = match (journal.desktop_icons.as_ref(), adapter.desktop_icon_state()) {
        (Some(snap), Ok(live)) => {
            should_restore_desktop_icons(snap, live.registry_hide_icons, live.shell_hide_icons)
        }
        (Some(snap), Err(_)) => snap.original_defview_visible,
        (None, _) => true,
    };
    if allow_restore {
        let _ = adapter.set_desktop_icons_visible(true);
        adapter.on_native_desktop_restored();
    }
    if let Some(ref mut d) = journal.desktop_icons {
        d.modified_by_deskr = false;
        d.mechanism = IconHideMechanism::None;
    }
    journal.bump_generation(current_epoch_secs());
    let _ = journal_store.save(journal);
    ctx.desktop_icons_hidden = false;
}

fn current_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_secs().max(1))
}
