//! Pure-Rust lifecycle event state machine for Explorer restarts, DPI, power, RDP, and UAC.

use std::collections::BTreeMap;

use deskr_core::{
    BoxId, BoxPlacement, MonitorDescriptor, SnapConfig, WorkspaceState, resolve_topology_placements,
};
use deskr_platform::{
    DesktopHierarchyInfo, DesktopLifecycleEvent, PlatformError, SettingChangeKind,
};

use crate::event_loop_sync::handle_taskbar_created;
pub use crate::event_loop_sync::poll_taskbar_settle;
pub use crate::lifecycle_adapter::LifecycleSurfaceAdapter;

/// Lifecycle state tracked across Explorer restarts, display changes, sleep/lock, and UAC switches.
#[derive(Debug, Clone, Default)]
pub struct HostLifecycleState {
    /// Latest detected shell hierarchy.
    pub hierarchy: Option<DesktopHierarchyInfo>,
    /// Latest enumerated monitors.
    pub monitors: Vec<MonitorDescriptor>,
    /// Active resolved placements per box.
    pub active_placements: BTreeMap<BoxId, BoxPlacement>,
    /// Whether system is suspended (`PBT_APMSUSPEND`).
    pub suspended: bool,
    /// Whether interactive session is locked (`WTS_SESSION_LOCK`).
    pub session_locked: bool,
    /// Whether active input desktop is non-Default (e.g. UAC secure desktop).
    pub in_secure_desktop: bool,
    /// Whether running inside a remote terminal session (RDP).
    pub is_remote: bool,
    /// Set to `true` on suspend/lock so the host flushes dirty persistence immediately.
    pub flush_requested: bool,
    /// Set to `true` on resume/unlock/Explorer restart so portal/inbox coordinator rescans.
    pub rescan_requested: bool,
    /// Set to `true` when `WM_ENDSESSION` requests immediate clean shutdown.
    pub shutdown_requested: bool,
    /// Bounded retry deadline (monotonic duration from host start) while waiting for `SHELLDLL_DefView` after `TaskbarCreated`.
    pub taskbar_retry_deadline_mono_ms: Option<u64>,
    /// Counter of `TaskbarCreated` recoveries processed.
    pub taskbar_recoveries: u32,
    /// Whether console display is currently powered off (`GUID_CONSOLE_DISPLAY_STATE == 0`).
    pub display_off: bool,
    /// Latest event-driven Battery Saver / Energy Saver status (`GUID_POWER_SAVING_STATUS`).
    pub battery_saver: Option<bool>,
}

impl HostLifecycleState {
    /// Initializes hierarchy, monitor list, and resolved placements at `--host` startup.
    pub fn initialize(
        &mut self,
        adapter: &dyn LifecycleSurfaceAdapter,
        workspace: &WorkspaceState,
        snap_cfg: &SnapConfig,
    ) -> Result<(), PlatformError> {
        self.monitors = adapter.enumerate_monitors()?;
        self.active_placements = resolve_topology_placements(workspace, &self.monitors, snap_cfg);
        self.hierarchy = Some(adapter.detect_hierarchy()?);
        Ok(())
    }
}

/// Applies a single [`DesktopLifecycleEvent`] to `state`, invoking `adapter` cleanly.
pub fn handle_lifecycle_event(
    state: &mut HostLifecycleState,
    event: DesktopLifecycleEvent,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    workspace: &WorkspaceState,
    snap_cfg: &SnapConfig,
    hide_icons_enabled: bool,
    safe_mode: bool,
) -> Result<(), PlatformError> {
    match event {
        DesktopLifecycleEvent::TaskbarCreated => {
            adapter.on_xaml_shell_event(true);
            handle_taskbar_created(
                state,
                adapter,
                workspace,
                snap_cfg,
                hide_icons_enabled,
                safe_mode,
            )
        }
        DesktopLifecycleEvent::DisplayChanged => {
            handle_display_or_workarea_change(state, adapter, workspace, snap_cfg)
        }
        DesktopLifecycleEvent::SettingChanged(kind) => {
            handle_setting_changed(state, kind, adapter, workspace, snap_cfg)
        }
        DesktopLifecycleEvent::DpiChanged { hwnd, dpi, rect_px } => {
            adapter.on_visual_preferences_changed();
            adapter.resize_box_dpi(hwnd, dpi, rect_px)
        }
        DesktopLifecycleEvent::PowerSuspend
        | DesktopLifecycleEvent::PowerResume
        | DesktopLifecycleEvent::PowerSettingChanged { .. } => {
            handle_power_event(state, event, adapter, workspace, snap_cfg)
        }
        DesktopLifecycleEvent::SessionLocked
        | DesktopLifecycleEvent::SessionUnlocked
        | DesktopLifecycleEvent::RemoteSessionChanged { .. }
        | DesktopLifecycleEvent::DesktopSwitched { .. }
        | DesktopLifecycleEvent::SessionEnding => {
            handle_session_event(state, event, adapter, workspace, snap_cfg)
        }
        DesktopLifecycleEvent::VirtualDesktopCloakedChanged { .. }
        | DesktopLifecycleEvent::ForegroundOrMinimizeEnded => {
            if !state.in_secure_desktop && !state.suspended && !state.session_locked {
                verify_z_order_if_ready(state, adapter)?;
                adapter.on_xaml_shell_event(false);
            }
            Ok(())
        }
        DesktopLifecycleEvent::UserActivityResumed => Ok(()),
    }
}

fn handle_display_or_workarea_change(
    state: &mut HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    workspace: &WorkspaceState,
    snap_cfg: &SnapConfig,
) -> Result<(), PlatformError> {
    adapter.on_visual_preferences_changed();
    adapter.on_wallpaper_changed();
    adapter.on_xaml_shell_event(false);
    handle_topology_or_workarea_change(state, adapter, workspace, snap_cfg)
}

fn handle_setting_changed(
    state: &mut HostLifecycleState,
    kind: SettingChangeKind,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    workspace: &WorkspaceState,
    snap_cfg: &SnapConfig,
) -> Result<(), PlatformError> {
    match kind {
        SettingChangeKind::WorkArea | SettingChangeKind::DpiOrScale => {
            handle_display_or_workarea_change(state, adapter, workspace, snap_cfg)
        }
        SettingChangeKind::Wallpaper => {
            adapter.on_wallpaper_changed();
            Ok(())
        }
        _ => {
            adapter.on_visual_preferences_changed();
            adapter.on_xaml_shell_event(false);
            Ok(())
        }
    }
}

fn handle_power_event(
    state: &mut HostLifecycleState,
    event: DesktopLifecycleEvent,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    workspace: &WorkspaceState,
    snap_cfg: &SnapConfig,
) -> Result<(), PlatformError> {
    match event {
        DesktopLifecycleEvent::PowerSuspend => {
            state.suspended = true;
            state.flush_requested = true;
            let _ = adapter.set_efficiency_mode(true);
            Ok(())
        }
        DesktopLifecycleEvent::PowerResume => {
            state.suspended = false;
            state.rescan_requested = true;
            let _ = adapter.set_efficiency_mode(false);
            adapter.on_wallpaper_changed();
            handle_topology_or_workarea_change(state, adapter, workspace, snap_cfg)
        }
        DesktopLifecycleEvent::PowerSettingChanged {
            display_off,
            battery_saver,
        } => {
            if let Some(off) = display_off {
                state.display_off = off;
            }
            if let Some(bs) = battery_saver {
                state.battery_saver = Some(bs);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn handle_session_event(
    state: &mut HostLifecycleState,
    event: DesktopLifecycleEvent,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    workspace: &WorkspaceState,
    snap_cfg: &SnapConfig,
) -> Result<(), PlatformError> {
    match event {
        DesktopLifecycleEvent::SessionLocked => {
            state.session_locked = true;
            state.flush_requested = true;
            let _ = adapter.set_efficiency_mode(true);
            Ok(())
        }
        DesktopLifecycleEvent::SessionUnlocked => {
            state.session_locked = false;
            state.rescan_requested = true;
            let _ = adapter.set_efficiency_mode(false);
            adapter.on_wallpaper_changed();
            verify_z_order_if_ready(state, adapter)
        }
        DesktopLifecycleEvent::RemoteSessionChanged { is_remote } => {
            state.is_remote = is_remote;
            state.rescan_requested = true;
            handle_topology_or_workarea_change(state, adapter, workspace, snap_cfg)
        }
        DesktopLifecycleEvent::DesktopSwitched { is_default_desktop } => {
            let was_secure = state.in_secure_desktop;
            state.in_secure_desktop = !is_default_desktop;
            if is_default_desktop && was_secure {
                verify_z_order_if_ready(state, adapter)?;
            }
            Ok(())
        }
        DesktopLifecycleEvent::SessionEnding => {
            state.shutdown_requested = true;
            state.flush_requested = true;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn handle_topology_or_workarea_change(
    state: &mut HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    workspace: &WorkspaceState,
    snap_cfg: &SnapConfig,
) -> Result<(), PlatformError> {
    if let Ok(h) = adapter.detect_hierarchy() {
        state.hierarchy = Some(h);
    }
    state.monitors = adapter.enumerate_monitors()?;
    state.active_placements = resolve_topology_placements(workspace, &state.monitors, snap_cfg);
    adapter.apply_placements(&state.active_placements, &state.monitors)?;
    verify_z_order_if_ready(state, adapter)
}

fn verify_z_order_if_ready(
    state: &HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
) -> Result<(), PlatformError> {
    if let Some(ref h) = state.hierarchy {
        adapter.verify_z_order(h.progman_hwnd)?;
    }
    Ok(())
}
