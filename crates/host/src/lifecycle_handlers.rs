//! Pure-Rust lifecycle event state machine for Explorer restarts, DPI, power, RDP, and UAC.

use std::collections::BTreeMap;
use std::time::Duration;

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, MonitorDescriptor, MotionConfig, RectI32,
    SnapConfig, WorkspaceState, resolve_topology_placements,
};
use deskr_features::store::RedbStore;
use deskr_platform::{
    DesktopHierarchyInfo, DesktopLifecycleEvent, PlatformError, SettingChangeKind,
};

use crate::event_loop::FrameWaitHint;
use crate::event_loop_sync::handle_taskbar_created;
pub use crate::event_loop_sync::poll_taskbar_settle;

/// Platform surface operations driven by [`handle_lifecycle_event`].
pub trait LifecycleSurfaceAdapter {
    /// Detects the active shell hierarchy (`Progman` / `SHELLDLL_DefView` / `WorkerW`).
    fn detect_hierarchy(&self) -> Result<DesktopHierarchyInfo, PlatformError>;

    /// Enumerates connected monitors with stable IDs and DPI.
    fn enumerate_monitors(&self) -> Result<Vec<MonitorDescriptor>, PlatformError>;

    /// Shows or hides native desktop icons (`ADR-0001`).
    fn set_desktop_icons_visible(&mut self, visible: bool) -> Result<(), PlatformError>;

    /// Re-attaches surviving box windows or recreates destroyed ones (rebuilding D2D surfaces).
    fn reattach_or_recreate_boxes(
        &mut self,
        desktop_root_hwnd: isize,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError>;

    /// Applies updated monitor-relative placements to live box windows and D2D surfaces.
    fn apply_placements(
        &mut self,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError>;

    /// Updates cached placements and marks dirty boxes for spring animation without snapping Win32 bounds.
    fn sync_placements_only(
        &mut self,
        _placements: &BTreeMap<BoxId, BoxPlacement>,
        _monitors: &[MonitorDescriptor],
    ) {
    }

    /// Resizes a box's D2D surface and re-renders after `WM_DPICHANGED`.
    fn resize_box_dpi(
        &mut self,
        hwnd: isize,
        dpi: u32,
        rect_px: RectI32,
    ) -> Result<(), PlatformError>;

    /// Verifies and repairs `HWND_BOTTOM` Z-order relative to `progman_hwnd`.
    fn verify_z_order(&mut self, progman_hwnd: isize) -> Result<(), PlatformError>;

    /// Toggles OS EcoQoS efficiency mode during sleep/lock.
    fn set_efficiency_mode(&self, enabled: bool) -> Result<(), PlatformError>;

    /// Synchronizes live box windows and optional unboxed overlay after workspace/config changes.
    fn sync_box_windows(
        &mut self,
        _desktop_root_hwnd: isize,
        _workspace: &WorkspaceState,
        _placements: &BTreeMap<BoxId, BoxPlacement>,
        _monitors: &[MonitorDescriptor],
        _unboxed_enabled: bool,
    ) -> Result<(), PlatformError> {
        Ok(())
    }

    /// Re-probes live OS visual/accessibility preferences and marks affected boxes dirty.
    fn on_visual_preferences_changed(&mut self) {}

    /// Invalidates cached wallpaper pre-blur state after `WM_SETTINGCHANGE(Wallpaper)`.
    fn on_wallpaper_changed(&mut self) {}

    /// Synchronizes hardware-accelerated live video wallpaper playback, pause state, and Z-order.
    fn sync_live_wallpaper(
        &mut self,
        _config: &deskr_core::WallpaperConfig,
        _paused: bool,
        _safe_mode: bool,
        _desktop_root_hwnd: Option<isize>,
        _monitors: &[MonitorDescriptor],
    ) {}

    /// Marks desktop widget surfaces dirty for immediate redraw (`M3`).
    fn on_widgets_changed(&mut self) {}

    /// Drains desktop widget pointer/keyboard events (`true` when `config.widgets` mutated).
    fn process_widget_inputs(
        &mut self,
        _config: &mut Config,
        _widget_host: &mut deskr_features::widget_host::WidgetHost,
        _monitors: &[MonitorDescriptor],
        _now_mono: Duration,
    ) -> bool { false }

    /// Synchronizes and renders dirty single-process desktop widget surfaces (`M3`).
    fn step_and_render_widgets(
        &mut self,
        _config: &Config,
        _widget_host: &deskr_features::widget_host::WidgetHost,
        _desktop_root_hwnd: Option<isize>,
        _monitors: &[MonitorDescriptor],
        _boxes_visible: bool,
        _now_epoch_secs: u64,
    ) {}

    /// Synchronizes Windows 11 XAML Taskbar/Start styling; returns `(kill_switch_reason, status)`.
    fn sync_xaml_styler(
        &mut self, _config: &Config, _safe_mode: bool, _data_dir: &std::path::Path,
        _reenable: bool, _now_mono: Duration,
    ) -> (Option<String>, deskr_ipc::XamlStylerStatusInfo) {
        (None, deskr_ipc::XamlStylerStatusInfo::default())
    }
    /// Event-driven shell state notification (`TaskbarCreated`, maximize/restore, display/theme).
    fn on_xaml_shell_event(&mut self, _is_taskbar_created: bool) {}
    /// Re-registers the system tray icon after Explorer restarts (`TaskbarCreated`).
    fn on_taskbar_created_tray(&mut self) {}

    /// Drains pending pointer, keyboard, drop, hotkey, and tray inputs; returns `true` to restore defaults.
    #[allow(clippy::too_many_arguments)]
    fn process_inputs_and_drops(
        &mut self,
        _doc: &mut DesktopDocument,
        _config: &mut Config,
        _motion: &MotionConfig,
        _persistence: &mut deskr_features::persistence::DebouncedPersistence,
        _boxes_visible: &mut bool,
        _layout_dirty: &mut bool,
        _shutdown_requested: &mut bool,
        _monitors: &[MonitorDescriptor],
        _now_mono: Duration,
        _now_epoch_secs: u64,
    ) -> bool { false }

    /// Steps animations, drains lazy icons, renders dirty boxes, and returns wait hints.
    fn step_frame_and_render(
        &mut self,
        _doc: &DesktopDocument,
        _config: &Config,
        _motion: &MotionConfig,
        _boxes_visible: bool,
        _now_mono: Duration,
    ) -> FrameWaitHint { FrameWaitHint::default() }

    /// Persists the bounded `icon_cache_index` during debounced `redb` flushes.
    fn sync_icon_index(&self, _store: &RedbStore, _now_epoch_secs: u64) {}

    /// Invalidates stale cached icons reported by `PortalInboxCoordinator` batches.
    fn invalidate_icons(&mut self, _report: &deskr_features::portal_inbox::ReconcileReport) {}

    /// Updates cached Safe Mode state for adapter config side effects.
    fn set_safe_mode(&mut self, _safe_mode: bool) {}

    /// Returns `true` only when replacement Box surfaces have been created, shown, and rendered.
    fn has_displayed_box_surfaces(&self) -> bool { true }

    /// Returns `true` when the rendered unboxed desktop overlay is healthy (or has zero unboxed items).
    fn has_healthy_unboxed_overlay(&self) -> bool { true }
    /// Returns `true` when the empty-desktop quick-hide backdrop is live and able to catch double-click restore.
    fn has_valid_quick_hide_backdrop(&self) -> bool { false }

    /// Returns `true` while the user is actively dragging/resizing a Box surface (pauses disk flush).
    fn is_box_drag_active(&self) -> bool { false }
    /// Returns `true` if direct desktop-box input/D&D mutated `DesktopDocument` since last check.
    fn take_workspace_changed(&mut self) -> bool { false }
    /// Returns `true` if `SHELLDLL_DefView` or `SysListView32` is currently visible (fast probe).
    fn is_native_desktop_visible_fast(&self) -> bool { false }
    /// Reads current native desktop icon visibility state (used for Explorer restart / stale-state checks).
    fn desktop_icon_state(&self) -> Result<deskr_platform::DesktopIconState, PlatformError> {
        Err(PlatformError::Unsupported("desktop_icon_state"))
    }
    /// Returns the PID of `explorer.exe` currently owning `SHELLDLL_DefView`, if detected.
    fn current_explorer_pid(&self) -> Option<u32> { None }
}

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
            handle_taskbar_created(state, adapter, workspace, snap_cfg, hide_icons_enabled, safe_mode)
        }
        DesktopLifecycleEvent::DisplayChanged
        | DesktopLifecycleEvent::SettingChanged(
            SettingChangeKind::WorkArea | SettingChangeKind::DpiOrScale,
        ) => {
            adapter.on_visual_preferences_changed();
            adapter.on_wallpaper_changed();
            adapter.on_xaml_shell_event(false);
            handle_topology_or_workarea_change(state, adapter, workspace, snap_cfg)
        }
        DesktopLifecycleEvent::SettingChanged(SettingChangeKind::Wallpaper) => {
            adapter.on_wallpaper_changed();
            Ok(())
        }
        DesktopLifecycleEvent::SettingChanged(_) => {
            adapter.on_visual_preferences_changed();
            adapter.on_xaml_shell_event(false);
            Ok(())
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
