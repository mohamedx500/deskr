//! Windows `LifecycleSurfaceAdapter` bridging `deskr-host` to `WindowsDesktopManager`, `D2dRenderer`, D&D, tray, hotkeys, and animations.
#![cfg(windows)]

#[path = "host_surface_handoff.rs"]
mod handoff;
#[path = "host_surface_ops.rs"]
mod ops;

use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use deskr_core::config::{HotkeysConfig, PerformanceConfig};
use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, MonitorDescriptor, MotionConfig, RectI32,
    WallpaperConfig, WorkspaceState,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::store::RedbStore;
use deskr_host::{FrameWaitHint, LifecycleSurfaceAdapter};
use deskr_platform::{
    DesktopFolders, DesktopHierarchyInfo, DesktopHost, HostInputEvent, LiveWallpaperEngine,
    MonitorTopologyProvider, PlatformError, TrayHost,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::backdrop_window::DesktopBackdropWindow;
use deskr_platform_windows::cursor_overlay::WindowsCursorOverlay;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_session::set_efficiency_mode;
use deskr_platform_windows::hotkeys::WindowsHotkeyHost;
use deskr_platform_windows::live_wallpaper_engine::WindowsLiveWallpaperEngine;
use deskr_platform_windows::tray_icon::WindowsTrayIcon;
use deskr_platform_windows::xaml_styler_host::WindowsXamlStylerHost;
use deskr_render_d2d::D2dRenderer;

use crate::host_dnd::HostDndCoordinator;
use crate::host_render::HostRenderState;
use crate::host_unboxed::HostUnboxedState;
use crate::host_widgets::HostWidgetSurfaces;

pub(crate) struct WindowsSurfaceAdapter {
    pub(crate) host: WindowsDesktopHost,
    pub(crate) live_wallpaper: WindowsLiveWallpaperEngine,
    pub(crate) xaml_styler: WindowsXamlStylerHost,
    pub(crate) manager: WindowsDesktopManager,
    pub(crate) renderer: D2dRenderer,
    pub(crate) surface_ids: BTreeMap<BoxId, u64>,
    pub(crate) hwnd_to_box: BTreeMap<isize, BoxId>,
    pub(crate) safe_mode: bool,
    pub(crate) unboxed_enabled: bool,
    pub(crate) backdrop_enabled: bool,
    pub(crate) native_icons_hidden_by_deskr: bool,
    pub(crate) desktop_folders: Option<DesktopFolders>,
    pub(crate) unboxed: HostUnboxedState,
    pub(crate) render: HostRenderState,
    pub(crate) dnd: HostDndCoordinator,
    pub(crate) input_tx: mpsc::Sender<HostInputEvent>,
    pub(crate) input_rx: mpsc::Receiver<HostInputEvent>,
    pub(crate) wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    pub(crate) backdrop: Option<DesktopBackdropWindow>,
    pub(crate) last_backdrop_state: Option<(isize, RectI32)>,
    pub(crate) cursor_overlay: Option<WindowsCursorOverlay>,
    pub(crate) tray: Option<WindowsTrayIcon>,
    pub(crate) shell_menu:
        Option<deskr_platform_windows::shell_context_menu::WindowsShellContextMenu>,
    pub(crate) hotkeys: Option<WindowsHotkeyHost>,
    pub(crate) last_boxes_visible: bool,
    pub(crate) last_desktop_root: isize,
    pub(crate) last_hotkey_cfg: HotkeysConfig,
    pub(crate) last_locale: String,
    pub(crate) last_perf_cfg: PerformanceConfig,
    pub(crate) cached_monitors: Vec<MonitorDescriptor>,
    pub(crate) cached_placements: BTreeMap<BoxId, BoxPlacement>,
    pub(crate) cached_box_fingerprints: BTreeMap<BoxId, u64>,
    pub(crate) widgets: HostWidgetSurfaces,
    pub(crate) last_icon_style: deskr_core::DesktopIconStyleConfig,
}

impl LifecycleSurfaceAdapter for WindowsSurfaceAdapter {
    fn detect_hierarchy(&self) -> Result<DesktopHierarchyInfo, PlatformError> {
        self.host.detect_desktop_hierarchy()
    }

    fn enumerate_monitors(&self) -> Result<Vec<MonitorDescriptor>, PlatformError> {
        self.host.enumerate_monitors()
    }

    fn set_desktop_icons_visible(&mut self, visible: bool) -> Result<(), PlatformError> {
        if crate::host_adapter::is_headless_test_desktop() {
            self.native_icons_hidden_by_deskr = !visible;
            return Ok(());
        }
        let res = self.host.set_desktop_icons_visible(visible);
        if res.is_ok() {
            self.native_icons_hidden_by_deskr = !visible;
        }
        res
    }

    fn reattach_or_recreate_boxes(
        &mut self,
        desktop_root_hwnd: isize,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        self.reattach_or_recreate_boxes_op(desktop_root_hwnd, workspace, placements, monitors)
    }

    fn apply_placements(
        &mut self,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        self.apply_placements_op(placements, monitors)
    }

    fn sync_placements_only(
        &mut self,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) {
        self.sync_placements_only_op(placements, monitors);
    }

    fn resize_box_dpi(
        &mut self,
        hwnd: isize,
        dpi: u32,
        rect_px: RectI32,
    ) -> Result<(), PlatformError> {
        self.resize_box_dpi_op(hwnd, dpi, rect_px)
    }

    fn verify_z_order(&mut self, progman_hwnd: isize) -> Result<(), PlatformError> {
        self.verify_z_order_if_drifted(progman_hwnd);
        Ok(())
    }

    fn set_efficiency_mode(&self, enabled: bool) -> Result<(), PlatformError> {
        set_efficiency_mode(enabled)
    }

    fn sync_box_windows(
        &mut self,
        desktop_root_hwnd: isize,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
        unboxed_enabled: bool,
    ) -> Result<(), PlatformError> {
        self.sync_box_windows_op(
            desktop_root_hwnd,
            workspace,
            placements,
            monitors,
            unboxed_enabled,
        )
    }

    fn on_visual_preferences_changed(&mut self) {
        self.render.refresh_visual_prefs(&self.last_locale);
        self.widgets.mark_dirty();
    }

    fn on_wallpaper_changed(&mut self) {
        self.render
            .preblur_cache
            .invalidate_wallpapers(&mut self.renderer);
        self.unboxed.release_cover_bitmap(&mut self.renderer);
        self.live_wallpaper.pin_bottom();
        self.render.mark_all_dirty();
        self.widgets.mark_dirty();
    }

    fn sync_live_wallpaper(
        &mut self,
        cfg: &WallpaperConfig,
        paused: bool,
        safe_mode: bool,
        desktop_root_hwnd: Option<isize>,
        monitors: &[MonitorDescriptor],
    ) {
        self.sync_live_wallpaper_op(cfg, paused, safe_mode, desktop_root_hwnd, monitors);
    }

    fn on_widgets_changed(&mut self) {
        self.widgets.mark_dirty();
    }

    fn process_widget_inputs(
        &mut self,
        config: &mut Config,
        widget_host: &mut deskr_features::widget_host::WidgetHost,
        monitors: &[MonitorDescriptor],
        now_mono: Duration,
    ) -> bool {
        self.widgets
            .drain_inputs(config, widget_host, monitors, now_mono)
    }

    fn step_and_render_widgets(
        &mut self,
        config: &Config,
        widget_host: &deskr_features::widget_host::WidgetHost,
        desktop_root_hwnd: Option<isize>,
        monitors: &[MonitorDescriptor],
        boxes_visible: bool,
        now_epoch_secs: u64,
    ) {
        self.step_and_render_widgets_op(
            config,
            widget_host,
            desktop_root_hwnd,
            monitors,
            boxes_visible,
            now_epoch_secs,
        );
    }

    fn sync_xaml_styler(
        &mut self,
        config: &Config,
        safe_mode: bool,
        data_dir: &std::path::Path,
        reenable: bool,
        now_mono: Duration,
    ) -> (Option<String>, deskr_ipc::XamlStylerStatusInfo) {
        self.sync_xaml_styler_op(config, safe_mode, data_dir, reenable, now_mono)
    }

    fn on_xaml_shell_event(&mut self, is_taskbar_created: bool) {
        if !crate::host_adapter::is_headless_test_desktop() {
            self.xaml_styler.on_shell_event(is_taskbar_created);
        }
    }

    fn on_taskbar_created_tray(&mut self) {
        if let Some(ref mut tray) = self.tray {
            let _ = tray.re_register();
        }
    }

    fn process_inputs_and_drops(
        &mut self,
        doc: &mut DesktopDocument,
        config: &mut Config,
        motion: &MotionConfig,
        persistence: &mut DebouncedPersistence,
        boxes_visible: &mut bool,
        layout_dirty: &mut bool,
        shutdown_requested: &mut bool,
        monitors: &[MonitorDescriptor],
        now_mono: Duration,
        now_epoch_secs: u64,
    ) -> bool {
        self.process_inputs_and_drops_op(
            doc,
            config,
            motion,
            persistence,
            boxes_visible,
            layout_dirty,
            shutdown_requested,
            monitors,
            now_mono,
            now_epoch_secs,
        )
    }

    fn step_frame_and_render(
        &mut self,
        doc: &DesktopDocument,
        config: &Config,
        motion: &MotionConfig,
        boxes_visible: bool,
        now_mono: Duration,
    ) -> FrameWaitHint {
        self.step_frame_and_render_op(doc, config, motion, boxes_visible, now_mono)
    }

    fn sync_icon_index(&self, store: &RedbStore, now_epoch_secs: u64) {
        self.render.sync_icon_index(
            store,
            now_epoch_secs,
            self.last_perf_cfg.icon_cache_max_entries,
        );
        self.unboxed.save_positions_if_dirty(store);
    }

    fn invalidate_icons(&mut self, report: &deskr_features::portal_inbox::ReconcileReport) {
        if self
            .render
            .icons
            .invalidate_stale(report, &mut self.renderer)
            > 0
        {
            self.render.mark_all_dirty();
            self.unboxed.mark_dirty();
        }
    }

    fn set_safe_mode(&mut self, safe_mode: bool) {
        self.safe_mode = safe_mode;
        if safe_mode {
            self.shell_menu = None;
        }
    }

    fn has_displayed_box_surfaces(&self) -> bool {
        self.render.last_render_ok
            && !self.surface_ids.is_empty()
            && self.surface_ids.keys().all(|&id| {
                self.manager
                    .get(id)
                    .is_some_and(|w| w.is_valid_and_visible())
            })
    }

    fn has_healthy_unboxed_overlay(&self) -> bool {
        !self.unboxed_enabled
            || crate::host_adapter::is_headless_test_desktop()
            || self
                .unboxed
                .is_healthy(&self.manager, self.native_icons_hidden_by_deskr)
    }

    fn has_valid_quick_hide_backdrop(&self) -> bool {
        crate::host_adapter::is_headless_test_desktop()
            || self
                .backdrop
                .as_ref()
                .is_some_and(DesktopBackdropWindow::is_valid_and_visible)
    }

    fn is_box_drag_active(&self) -> bool {
        self.render
            .interactions
            .values()
            .any(|i| i.is_dragging_box())
    }

    fn take_workspace_changed(&mut self) -> bool {
        std::mem::take(&mut self.render.workspace_changed)
    }

    fn is_native_desktop_visible_fast(&self) -> bool {
        !crate::host_adapter::is_headless_test_desktop()
            && deskr_platform_windows::icon_visibility::is_native_desktop_visible_fast()
    }

    fn desktop_icon_state(&self) -> Result<deskr_platform::DesktopIconState, PlatformError> {
        if crate::host_adapter::is_headless_test_desktop() {
            Err(PlatformError::Unsupported("headless"))
        } else {
            self.host.desktop_icon_state()
        }
    }

    fn has_boxed_desktop_items(&self, workspace: &WorkspaceState) -> bool {
        crate::host_input_actions::workspace_has_desktop_items(
            workspace,
            self.desktop_folders.as_ref(),
        )
    }

    fn prepare_native_desktop_hide(&mut self) {
        self.prepare_native_desktop_hide_op();
    }

    fn on_native_desktop_hidden(&mut self) {
        self.on_native_desktop_hidden_op();
    }

    fn prepare_native_desktop_restore(&mut self) {
        self.prepare_native_desktop_restore_op();
    }

    fn commit_native_desktop_positions_visible(&mut self) {
        self.commit_native_desktop_positions_visible_op();
    }

    fn on_native_desktop_restored(&mut self) {
        self.on_native_desktop_restored_op();
    }

    fn current_explorer_pid(&self) -> Option<u32> {
        (!crate::host_adapter::is_headless_test_desktop())
            .then(deskr_platform_windows::icon_visibility::current_explorer_pid)
            .flatten()
    }
}
