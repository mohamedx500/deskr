//! Windows `LifecycleSurfaceAdapter` bridging `deskr-host` to `WindowsDesktopManager`, `D2dRenderer`, D&D, tray, hotkeys, and animations.
#![cfg(windows)]

use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use deskr_core::config::{HotkeysConfig, PerformanceConfig};
use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, MonitorDescriptor, MotionConfig, RectI32,
    WallpaperConfig, WorkspaceState, placement_to_screen_px,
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
use deskr_ui_kit::RendererBackend;

use crate::host_adapter::build_window_specs;
use crate::host_dnd::HostDndCoordinator;
use crate::host_input::{HostInputContext, drain_host_inputs};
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
    pub(crate) desktop_folders: Option<DesktopFolders>,
    pub(crate) unboxed: HostUnboxedState,
    pub(crate) render: HostRenderState,
    pub(crate) dnd: HostDndCoordinator,
    pub(crate) input_tx: mpsc::Sender<HostInputEvent>,
    pub(crate) input_rx: mpsc::Receiver<HostInputEvent>,
    pub(crate) wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    pub(crate) backdrop: Option<DesktopBackdropWindow>,
    pub(crate) cursor_overlay: Option<WindowsCursorOverlay>,
    pub(crate) tray: Option<WindowsTrayIcon>,
    pub(crate) shell_menu: Option<deskr_platform_windows::shell_context_menu::WindowsShellContextMenu>,
    pub(crate) hotkeys: Option<WindowsHotkeyHost>,
    pub(crate) last_boxes_visible: bool,
    pub(crate) last_desktop_root: isize,
    pub(crate) last_hotkey_cfg: HotkeysConfig,
    pub(crate) last_locale: String,
    pub(crate) last_perf_cfg: PerformanceConfig,
    pub(crate) cached_monitors: Vec<MonitorDescriptor>,
    pub(crate) cached_placements: BTreeMap<BoxId, BoxPlacement>,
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
        if crate::host_adapter::is_headless_test_desktop() { return Ok(()); }
        self.host.set_desktop_icons_visible(visible)
    }

    fn reattach_or_recreate_boxes(
        &mut self,
        desktop_root_hwnd: isize,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        self.last_desktop_root = desktop_root_hwnd;
        self.cached_monitors = monitors.to_vec();
        self.cached_placements = placements.clone();
        let specs = build_window_specs(workspace, placements, monitors);
        let recreated = self
            .manager
            .reattach_or_recreate_all(desktop_root_hwnd, &specs)?;
        for box_id in recreated {
            if let Some(old_sid) = self.surface_ids.remove(&box_id) {
                let _ = self.renderer.destroy_surface(old_sid);
            }
            self.ensure_d2d_surface(box_id, &specs);
        }
        self.sync_auxiliary_surfaces(desktop_root_hwnd, workspace, monitors);
        self.render.mark_all_dirty();
        Ok(())
    }

    fn apply_placements(
        &mut self,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        self.cached_monitors = monitors.to_vec();
        self.cached_placements = placements.clone();
        let Some(fallback) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else { return Ok(()); };
        let headless = crate::host_adapter::is_headless_test_desktop();
        for (&box_id, pl) in placements {
            let mon = monitors.iter().find(|m| m.stable_id == pl.monitor_id).unwrap_or(fallback);
            let (mut x, mut y, w, h) = placement_to_screen_px(pl, mon);
            if headless { x = -32_000; y = -32_000; }
            self.manager.reposition_px(box_id, x, y, w, h)?;
            if let Some(&sid) = self.surface_ids.get(&box_id) {
                let _ = self.renderer.resize_surface(sid, w as u32, h as u32, mon.dpi.max(96) as f32);
            }
        }
        let _ = self.renderer.commit_batch();
        self.render.mark_all_dirty();
        Ok(())
    }

    fn sync_placements_only(
        &mut self,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) {
        self.cached_monitors = monitors.to_vec();
        self.cached_placements = placements.clone();
        self.render.mark_all_dirty();
    }

    fn resize_box_dpi(
        &mut self,
        hwnd: isize,
        dpi: u32,
        rect_px: RectI32,
    ) -> Result<(), PlatformError> {
        if self.widgets.resize_dpi(hwnd, dpi, rect_px, &mut self.renderer) { return Ok(()); }
        if let Some(&box_id) = self.hwnd_to_box.get(&hwnd)
            && let Some(&sid) = self.surface_ids.get(&box_id)
        {
            let _ = self.renderer.resize_surface(
                sid,
                rect_px.width.max(1) as u32,
                rect_px.height.max(1) as u32,
                dpi.max(96) as f32,
            );
            let _ = self.renderer.commit_batch();
            self.render.mark_box_dirty(box_id);
        }
        Ok(())
    }

    fn verify_z_order(&mut self, _progman_hwnd: isize) -> Result<(), PlatformError> {
        let order: Vec<BoxId> = self.cached_placements.keys().copied().collect();
        self.restack_with_box_order(&order);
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
        self.last_desktop_root = desktop_root_hwnd;
        self.cached_monitors = monitors.to_vec();
        self.cached_placements = placements.clone();
        self.unboxed_enabled = unboxed_enabled;
        let specs = build_window_specs(workspace, placements, monitors);
        let desired_ids: std::collections::BTreeSet<BoxId> = specs.iter().map(|(id, _)| *id).collect();
        let stale: Vec<BoxId> = self.surface_ids.keys().copied().filter(|id| !desired_ids.contains(id)).collect();
        for id in stale {
            if let Some(sid) = self.surface_ids.remove(&id) {
                let _ = self.renderer.destroy_surface(sid);
            }
            self.hwnd_to_box.retain(|_, &mut b| b != id);
        }
        let created = self.manager.sync_boxes(desktop_root_hwnd, &specs)?;
        for box_id in created {
            self.ensure_d2d_surface(box_id, &specs);
        }
        self.sync_auxiliary_surfaces(desktop_root_hwnd, workspace, monitors);
        self.render.mark_all_dirty();
        Ok(())
    }

    fn on_visual_preferences_changed(&mut self) {
        self.render.refresh_visual_prefs(&self.last_locale);
        self.widgets.mark_dirty();
    }

    fn on_wallpaper_changed(&mut self) {
        self.render.preblur_cache.invalidate_wallpapers(&mut self.renderer);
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
        let prev = self.live_wallpaper.raw_hwnd();
        let headless = crate::host_adapter::is_headless_test_desktop();
        crate::host_live_wallpaper::sync_host_live_wallpaper(
            &mut self.live_wallpaper, cfg, paused, safe_mode, headless, desktop_root_hwnd, monitors,
        );
        if self.live_wallpaper.raw_hwnd() != prev {
            let order: Vec<BoxId> = self.cached_placements.keys().copied().collect();
            self.restack_with_box_order(&order);
        }
    }

    fn on_widgets_changed(&mut self) { self.widgets.mark_dirty(); }

    fn process_widget_inputs(
        &mut self,
        config: &mut Config,
        widget_host: &mut deskr_features::widget_host::WidgetHost,
        monitors: &[MonitorDescriptor],
        now_mono: Duration,
    ) -> bool {
        self.widgets.drain_inputs(config, widget_host, monitors, now_mono)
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
        if self.widgets.step_and_render(
            config, widget_host, desktop_root_hwnd, monitors, boxes_visible,
            &self.render.catalog, &self.render.visual_prefs, &self.render.os_build,
            &mut self.renderer, now_epoch_secs,
        ) {
            let order: Vec<BoxId> = self.cached_placements.keys().copied().collect();
            self.restack_with_box_order(&order);
        }
    }

    fn sync_xaml_styler(
        &mut self, config: &Config, safe_mode: bool, data_dir: &std::path::Path, reenable: bool, now_mono: Duration,
    ) -> (Option<String>, deskr_ipc::XamlStylerStatusInfo) {
        if crate::host_adapter::is_headless_test_desktop() { return (None, self.xaml_styler.status(&config.themes.personalization)); }
        if reenable { self.xaml_styler.reset_circuit_breaker(); }
        let trip = self.xaml_styler.sync(&config.themes.personalization, config.appearance.custom_accent_rgb, safe_mode, data_dir, now_mono);
        (trip, self.xaml_styler.status(&config.themes.personalization))
    }
    fn on_xaml_shell_event(&mut self, is_taskbar_created: bool) {
        if !crate::host_adapter::is_headless_test_desktop() { self.xaml_styler.on_shell_event(is_taskbar_created); }
    }
    fn on_taskbar_created_tray(&mut self) {
        if let Some(ref mut tray) = self.tray { let _ = tray.re_register(); }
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
        let mut restore_defaults_requested = false;
        {
            let mut hctx = HostInputContext {
                doc, config, motion, persistence, boxes_visible, layout_dirty, shutdown_requested,
                restore_defaults_requested: &mut restore_defaults_requested,
                monitors, cached_placements: &mut self.cached_placements, manager: &self.manager,
                renderer: &mut self.renderer, render: &mut self.render,
                unboxed: &mut self.unboxed, dnd: &mut self.dnd,
                tray: self.tray.as_mut().map(|t| t as &mut dyn TrayHost),
                now_mono, now_epoch_secs,
            };
            drain_host_inputs(&self.input_rx, &mut hctx);
        }
        if let Some(top_box) = self.render.raise_box_request.take() {
            self.raise_box_within_desktop_layer(doc.state(), top_box);
        }
        let (doc_changed, _tab_switched) = self.dnd.drain_and_apply(doc, now_epoch_secs);
        if doc_changed {
            crate::host_input_actions::ensure_dedup_on_desktop_drop(
                doc, config, self.desktop_folders.as_ref(), self.safe_mode,
            );
            persistence.mark_dirty(now_mono);
            *layout_dirty = true;
            self.render.workspace_changed = true;
            self.render.mark_all_dirty();
            self.unboxed.mark_dirty();
        } else if self.unboxed.has_dirty_positions() && !persistence.is_dirty() {
            persistence.mark_dirty(now_mono);
        }
        restore_defaults_requested
    }

    fn step_frame_and_render(
        &mut self,
        doc: &DesktopDocument,
        config: &Config,
        motion: &MotionConfig,
        boxes_visible: bool,
        now_mono: Duration,
    ) -> FrameWaitHint {
        self.sync_config_side_effects(config, boxes_visible, !doc.state().boxes.is_empty());
        let placements = if self.cached_placements.is_empty() { &doc.state().default_layouts } else { &self.cached_placements };
        let eff_unboxed = self.unboxed_enabled && !crate::host_adapter::is_headless_test_desktop();
        let hint = self.render.step_and_render(
            &self.manager, &mut self.renderer, &self.surface_ids, placements,
            &self.cached_monitors, doc, config, motion, boxes_visible,
            &self.dnd, &mut self.unboxed, eff_unboxed, now_mono,
        );
        if std::mem::take(&mut self.render.visibility_restack_needed) {
            self.restack_all_surfaces(doc.state());
        }
        hint
    }

    fn sync_icon_index(&self, store: &RedbStore, now_epoch_secs: u64) {
        self.render.sync_icon_index(store, now_epoch_secs, self.last_perf_cfg.icon_cache_max_entries);
        self.unboxed.save_positions_if_dirty(store);
    }

    fn invalidate_icons(&mut self, report: &deskr_features::portal_inbox::ReconcileReport) {
        if self.render.icons.invalidate_stale(report, &mut self.renderer) > 0 {
            self.render.mark_all_dirty();
            self.unboxed.mark_dirty();
        }
    }

    fn set_safe_mode(&mut self, safe_mode: bool) {
        self.safe_mode = safe_mode;
        if safe_mode { self.shell_menu = None; }
    }

    fn has_displayed_box_surfaces(&self) -> bool {
        self.render.last_render_ok && !self.surface_ids.is_empty()
            && self.surface_ids.keys().all(|&id| self.manager.get(id).is_some_and(|w| w.is_valid_and_visible()))
    }

    fn has_healthy_unboxed_overlay(&self) -> bool {
        !self.unboxed_enabled || crate::host_adapter::is_headless_test_desktop() || self.unboxed.is_healthy(&self.manager)
    }

    fn has_valid_quick_hide_backdrop(&self) -> bool {
        crate::host_adapter::is_headless_test_desktop()
            || self.backdrop.as_ref().is_some_and(DesktopBackdropWindow::is_valid_and_visible)
    }

    fn is_box_drag_active(&self) -> bool {
        self.render.interactions.values().any(|i| i.is_dragging_box())
    }

    fn take_workspace_changed(&mut self) -> bool {
        std::mem::take(&mut self.render.workspace_changed)
    }

    fn is_native_desktop_visible_fast(&self) -> bool {
        !crate::host_adapter::is_headless_test_desktop()
            && deskr_platform_windows::icon_visibility::is_native_desktop_visible_fast()
    }

    fn desktop_icon_state(&self) -> Result<deskr_platform::DesktopIconState, PlatformError> {
        if crate::host_adapter::is_headless_test_desktop() { Err(PlatformError::Unsupported("headless")) } else { self.host.desktop_icon_state() }
    }
    fn current_explorer_pid(&self) -> Option<u32> {
        (!crate::host_adapter::is_headless_test_desktop()).then(deskr_platform_windows::icon_visibility::current_explorer_pid).flatten()
    }
}
