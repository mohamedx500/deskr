//! Platform surface adapter trait driven by [`crate::lifecycle_handlers::handle_lifecycle_event`].

use std::collections::BTreeMap;
use std::time::Duration;

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, MonitorDescriptor, MotionConfig, RectI32,
    WorkspaceState,
};
use deskr_features::store::RedbStore;
use deskr_platform::{DesktopHierarchyInfo, PlatformError};

use crate::event_loop::FrameWaitHint;

/// Platform surface operations driven by [`crate::lifecycle_handlers::handle_lifecycle_event`].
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
    ) {
    }

    /// Marks desktop widget surfaces dirty for immediate redraw (`M3`).
    fn on_widgets_changed(&mut self) {}

    /// Drains desktop widget pointer/keyboard events (`true` when `config.widgets` mutated).
    fn process_widget_inputs(
        &mut self,
        _config: &mut Config,
        _widget_host: &mut deskr_features::widget_host::WidgetHost,
        _monitors: &[MonitorDescriptor],
        _now_mono: Duration,
    ) -> bool {
        false
    }

    /// Synchronizes and renders dirty single-process desktop widget surfaces (`M3`).
    fn step_and_render_widgets(
        &mut self,
        _config: &Config,
        _widget_host: &deskr_features::widget_host::WidgetHost,
        _desktop_root_hwnd: Option<isize>,
        _monitors: &[MonitorDescriptor],
        _boxes_visible: bool,
        _now_epoch_secs: u64,
    ) {
    }

    /// Synchronizes Windows 11 XAML Taskbar/Start styling; returns `(kill_switch_reason, status)`.
    fn sync_xaml_styler(
        &mut self,
        _config: &Config,
        _safe_mode: bool,
        _data_dir: &std::path::Path,
        _reenable: bool,
        _now_mono: Duration,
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
    ) -> bool {
        false
    }

    /// Steps animations, drains lazy icons, renders dirty boxes, and returns wait hints.
    fn step_frame_and_render(
        &mut self,
        _doc: &DesktopDocument,
        _config: &Config,
        _motion: &MotionConfig,
        _boxes_visible: bool,
        _now_mono: Duration,
    ) -> FrameWaitHint {
        FrameWaitHint::default()
    }

    /// Persists the bounded `icon_cache_index` during debounced `redb` flushes.
    fn sync_icon_index(&self, _store: &RedbStore, _now_epoch_secs: u64) {}

    /// Invalidates stale cached icons reported by `PortalInboxCoordinator` batches.
    fn invalidate_icons(&mut self, _report: &deskr_features::portal_inbox::ReconcileReport) {}

    /// Updates cached Safe Mode state for adapter config side effects.
    fn set_safe_mode(&mut self, _safe_mode: bool) {}

    /// Returns `true` only when replacement Box surfaces have been created, shown, and rendered.
    fn has_displayed_box_surfaces(&self) -> bool {
        true
    }

    /// Returns `true` when the rendered unboxed desktop overlay is healthy (or has zero unboxed items).
    fn has_healthy_unboxed_overlay(&self) -> bool {
        true
    }
    /// Returns `true` when the empty-desktop quick-hide backdrop is live and able to catch double-click restore.
    fn has_valid_quick_hide_backdrop(&self) -> bool {
        false
    }

    /// Returns `true` while the user is actively dragging/resizing a Box surface (pauses disk flush).
    fn is_box_drag_active(&self) -> bool {
        false
    }
    /// Returns `true` if direct desktop-box input/D&D mutated `DesktopDocument` since last check.
    fn take_workspace_changed(&mut self) -> bool {
        false
    }
    /// Returns `true` if `SHELLDLL_DefView` or `SysListView32` is currently visible (fast probe).
    fn is_native_desktop_visible_fast(&self) -> bool {
        false
    }
    /// Reads current native desktop icon visibility state (used for Explorer restart / stale-state checks).
    fn desktop_icon_state(&self) -> Result<deskr_platform::DesktopIconState, PlatformError> {
        Err(PlatformError::Unsupported("desktop_icon_state"))
    }
    /// Returns `true` only when at least one Box actually contains desktop-managed items
    /// requiring native desktop deduplication (strictly `false` for empty boxes).
    fn has_boxed_desktop_items(&self, workspace: &WorkspaceState) -> bool {
        workspace_has_any_boxed_items(workspace)
    }

    /// Invoked strictly BEFORE hiding native `SHELLDLL_DefView` (`SW_HIDE`) so `UnboxedDesktopOverlay`
    /// renders an opaque wallpaper-backed frame + icons and flushes DWM first (zero double-layer reflection).
    fn prepare_native_desktop_hide(&mut self) {}

    /// Invoked right after hiding native `SHELLDLL_DefView` completes (or aborts), returning
    /// `UnboxedDesktopOverlay` to normal transparent rendering and freeing temporary cover GPU memory.
    fn on_native_desktop_hidden(&mut self) {}

    /// Invoked strictly BEFORE unhiding native `SHELLDLL_DefView` (`SW_SHOW`) so `UnboxedDesktopOverlay`
    /// paints an opaque wallpaper-backed frame + icons above `SHELLDLL_DefView` and flushes DWM first.
    fn prepare_native_desktop_restore(&mut self) {}

    /// Invoked immediately AFTER `SHELLDLL_DefView` becomes visible behind the opaque handoff cover,
    /// applying queued `IFolderView::SelectAndPositionItems` + `RedrawWindow(RDW_UPDATENOW)` + `DwmFlush`
    /// while DWM actively repaints the visible desktop redirection surface.
    fn commit_native_desktop_positions_visible(&mut self) {}

    /// Invoked right after native `SHELLDLL_DefView` is visible and freshly composited behind the
    /// opaque cover, dismissing the cover, `UnboxedDesktopOverlay`, and `DesktopBackdropWindow`.
    fn on_native_desktop_restored(&mut self) {}

    /// Returns the PID of `explorer.exe` currently owning `SHELLDLL_DefView`, if detected.
    fn current_explorer_pid(&self) -> Option<u32> {
        None
    }
}

/// Returns `true` when at least one box contains at least one item.
#[must_use]
pub fn workspace_has_any_boxed_items(workspace: &WorkspaceState) -> bool {
    !workspace.boxes.is_empty()
        && workspace
            .boxes
            .iter()
            .any(|b| b.tabs.iter().any(|t| !t.item_ids.is_empty()))
}
