//! Windows live `PortalInboxCoordinator` construction and initial reconciliation for `--host`.
#![cfg(windows)]

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deskr_core::{BoxPlacement, RectDip, SnapConfig, resolve_topology_placements};
use deskr_features::portal_inbox::PortalInboxCoordinator;
use deskr_features::watcher_coalescer::CoalescerConfig;
use deskr_host::{HostLifecycleState, HostRuntimeContext};
use deskr_platform::DirectoryScanner;
use deskr_platform_windows::desktop_session::HostWakeupSignal;
use deskr_platform_windows::{WindowsFileWatcher, WindowsFilesystem};

/// Creates a live Windows [`PortalInboxCoordinator`] when Safe Mode is inactive,
/// synchronizes watches, and runs initial reconciliation if boxes or wizard state exist.
pub(crate) fn init_windows_portal_coordinator(
    ctx: &mut HostRuntimeContext,
    lifecycle: &mut HostLifecycleState,
    wakeup: &HostWakeupSignal,
    snap_cfg: &SnapConfig,
) -> Option<PortalInboxCoordinator> {
    if ctx.safe_mode {
        return None;
    }
    let default_inbox_placement = BoxPlacement {
        rect_dip: RectDip::new(396.0, 32.0, 320.0, 260.0),
        ..BoxPlacement::default()
    };
    let mut coord = PortalInboxCoordinator::new(
        Arc::new(WindowsFileWatcher::new()),
        Arc::new(WindowsFilesystem),
        CoalescerConfig::default(),
        default_inbox_placement,
        Some(wakeup.notifier()),
    )
    .ok()?;
    let desktop_folders = WindowsFilesystem.desktop_folders().ok();
    let watch_desktop = !ctx.safe_mode
        && ctx.config.general.hide_desktop_icons
        && ctx.config.general.unboxed_icons_stay_visible
        && crate::host_input_actions::workspace_has_desktop_items(
            ctx.doc.state(),
            desktop_folders.as_ref(),
        );
    if !ctx.doc.state().boxes.is_empty() || ctx.config.general.first_run_completed {
        let _ = coord.sync_watches_with_desktop(&ctx.doc, &ctx.config.boxes, watch_desktop);
        let now_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Ok(report) = coord.reconcile_initial(
            &mut ctx.doc,
            &ctx.config.boxes,
            Some(&mut ctx.persistence),
            Duration::ZERO,
            now_epoch,
        ) && report.changed
        {
            lifecycle.active_placements =
                resolve_topology_placements(ctx.doc.state(), &lifecycle.monitors, snap_cfg);
        }
    }
    Some(coord)
}
