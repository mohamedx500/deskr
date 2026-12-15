//! Inherent surface lifecycle, placement, input-pump, and frame-render helpers for `WindowsSurfaceAdapter`.
#![cfg(windows)]

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, MonitorDescriptor, MotionConfig, RectI32,
    WallpaperConfig, WorkspaceState, placement_to_screen_px,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_host::FrameWaitHint;
use deskr_platform::{LiveWallpaperEngine, PlatformError, TrayHost};
use deskr_ui_kit::RendererBackend;

use super::WindowsSurfaceAdapter;
use crate::host_adapter::build_window_specs;
use crate::host_input::{HostInputContext, drain_host_inputs};

impl WindowsSurfaceAdapter {
    pub(super) fn reattach_or_recreate_boxes_op(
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
        self.refresh_box_fingerprints(workspace, placements);
        self.sync_auxiliary_surfaces(desktop_root_hwnd, workspace, monitors, true);
        self.render.mark_all_dirty();
        Ok(())
    }

    pub(super) fn apply_placements_op(
        &mut self,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        self.cached_monitors = monitors.to_vec();
        self.cached_placements = placements.clone();
        let Some(fallback) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
            return Ok(());
        };
        let headless = crate::host_adapter::is_headless_test_desktop();
        for (&box_id, pl) in placements {
            let mon = monitors
                .iter()
                .find(|m| m.stable_id == pl.monitor_id)
                .unwrap_or(fallback);
            let (mut x, mut y, w, h) = placement_to_screen_px(pl, mon);
            if headless {
                x = -32_000;
                y = -32_000;
            }
            self.manager.reposition_px(box_id, x, y, w, h)?;
            if let Some(&sid) = self.surface_ids.get(&box_id) {
                let _ =
                    self.renderer
                        .resize_surface(sid, w as u32, h as u32, mon.dpi.max(96) as f32);
            }
        }
        self.render.mark_all_dirty();
        Ok(())
    }

    pub(super) fn resize_box_dpi_op(
        &mut self,
        hwnd: isize,
        dpi: u32,
        rect_px: RectI32,
    ) -> Result<(), PlatformError> {
        if self
            .widgets
            .resize_dpi(hwnd, dpi, rect_px, &mut self.renderer)
        {
            return Ok(());
        }
        if let Some(&box_id) = self.hwnd_to_box.get(&hwnd)
            && let Some(&sid) = self.surface_ids.get(&box_id)
        {
            let _ = self.renderer.resize_surface(
                sid,
                rect_px.width.max(1) as u32,
                rect_px.height.max(1) as u32,
                dpi.max(96) as f32,
            );
            self.render.mark_box_dirty(box_id);
        }
        Ok(())
    }

    pub(super) fn sync_box_windows_op(
        &mut self,
        desktop_root_hwnd: isize,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
        unboxed_enabled: bool,
    ) -> Result<(), PlatformError> {
        let env_changed =
            self.last_desktop_root != desktop_root_hwnd || self.cached_monitors != monitors;
        self.last_desktop_root = desktop_root_hwnd;
        self.cached_monitors = monitors.to_vec();
        self.cached_placements = placements.clone();
        self.unboxed_enabled = unboxed_enabled;
        let specs = build_window_specs(workspace, placements, monitors);
        let desired_ids: BTreeSet<BoxId> = specs.iter().map(|(id, _)| *id).collect();
        let stale: Vec<BoxId> = self
            .surface_ids
            .keys()
            .copied()
            .filter(|id| !desired_ids.contains(id))
            .collect();
        let removed_any = !stale.is_empty();
        for id in stale {
            if let Some(sid) = self.surface_ids.remove(&id) {
                let _ = self.renderer.destroy_surface(sid);
            }
            self.hwnd_to_box.retain(|_, &mut b| b != id);
        }
        let created = self.manager.sync_boxes(desktop_root_hwnd, &specs)?;
        let created_any = !created.is_empty();
        for &box_id in &created {
            self.ensure_d2d_surface(box_id, &specs);
            self.render.mark_box_dirty(box_id);
        }
        self.mark_dirty_boxes_from_fingerprints(workspace, placements, env_changed);
        self.sync_auxiliary_surfaces(
            desktop_root_hwnd,
            workspace,
            monitors,
            created_any || removed_any || env_changed,
        );
        Ok(())
    }

    pub(super) fn sync_live_wallpaper_op(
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
            &mut self.live_wallpaper,
            cfg,
            paused,
            safe_mode,
            headless,
            desktop_root_hwnd,
            monitors,
        );
        if self.live_wallpaper.raw_hwnd() != prev {
            self.live_wallpaper.pin_bottom();
        }
    }

    pub(super) fn step_and_render_widgets_op(
        &mut self,
        config: &Config,
        widget_host: &deskr_features::widget_host::WidgetHost,
        desktop_root_hwnd: Option<isize>,
        monitors: &[MonitorDescriptor],
        boxes_visible: bool,
        now_epoch_secs: u64,
    ) {
        if self.widgets.step_and_render(
            config,
            widget_host,
            desktop_root_hwnd,
            monitors,
            boxes_visible,
            &self.render.catalog,
            &self.render.visual_prefs,
            &self.render.os_build,
            &mut self.renderer,
            now_epoch_secs,
        ) {
            let order = self.ordered_box_ids_focused_top(self.cached_placements.keys().copied());
            self.restack_with_box_order(&order);
        }
    }

    pub(super) fn sync_xaml_styler_op(
        &mut self,
        config: &Config,
        safe_mode: bool,
        data_dir: &std::path::Path,
        reenable: bool,
        now_mono: Duration,
    ) -> (Option<String>, deskr_ipc::XamlStylerStatusInfo) {
        if crate::host_adapter::is_headless_test_desktop() {
            return (
                None,
                self.xaml_styler.status(&config.themes.personalization),
            );
        }
        if reenable {
            self.xaml_styler.reset_circuit_breaker();
        }
        let trip = self.xaml_styler.sync(
            &config.themes.personalization,
            config.appearance.custom_accent_rgb,
            safe_mode,
            data_dir,
            now_mono,
        );
        (
            trip,
            self.xaml_styler.status(&config.themes.personalization),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn process_inputs_and_drops_op(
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
                doc,
                config,
                motion,
                persistence,
                boxes_visible,
                layout_dirty,
                shutdown_requested,
                restore_defaults_requested: &mut restore_defaults_requested,
                monitors,
                cached_placements: &mut self.cached_placements,
                manager: &self.manager,
                renderer: &mut self.renderer,
                render: &mut self.render,
                unboxed: &mut self.unboxed,
                dnd: &mut self.dnd,
                tray: self.tray.as_mut().map(|t| t as &mut dyn TrayHost),
                now_mono,
                now_epoch_secs,
            };
            drain_host_inputs(&self.input_rx, &mut hctx);
        }
        if let Some(top_box) = self.render.raise_box_request.take() {
            self.raise_box_within_desktop_layer(doc.state(), top_box);
        }
        self.apply_post_input_dnd_updates(
            doc,
            config,
            persistence,
            layout_dirty,
            monitors,
            now_mono,
            now_epoch_secs,
        );
        restore_defaults_requested
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_post_input_dnd_updates(
        &mut self,
        doc: &mut DesktopDocument,
        config: &mut Config,
        persistence: &mut DebouncedPersistence,
        layout_dirty: &mut bool,
        monitors: &[MonitorDescriptor],
        now_mono: Duration,
        now_epoch_secs: u64,
    ) {
        let sum = crate::host_dnd_ops::drain_and_apply_dnd_ops(
            &self.dnd,
            doc,
            &mut self.render,
            &mut self.unboxed,
            &self.manager,
            monitors,
            self.desktop_folders.as_ref(),
            now_epoch_secs,
        );
        if sum.doc_changed {
            crate::host_input_actions::ensure_dedup_on_desktop_drop(
                doc,
                config,
                self.desktop_folders.as_ref(),
                self.safe_mode,
            );
            persistence.mark_dirty(now_mono);
            *layout_dirty = true;
            self.render.workspace_changed = true;
            if sum.dirty_boxes.is_empty() {
                self.render.mark_all_dirty();
            } else {
                for box_id in sum.dirty_boxes {
                    self.render.mark_box_dirty(box_id);
                }
            }
            self.unboxed.mark_dirty();
        } else if (sum.positions_changed || self.unboxed.has_dirty_positions())
            && !persistence.is_dirty()
        {
            persistence.mark_dirty(now_mono);
        }
    }

    pub(super) fn step_frame_and_render_op(
        &mut self,
        doc: &DesktopDocument,
        config: &Config,
        motion: &MotionConfig,
        boxes_visible: bool,
        now_mono: Duration,
    ) -> FrameWaitHint {
        let has_boxed_desktop = crate::host_input_actions::workspace_has_desktop_items(
            doc.state(),
            self.desktop_folders.as_ref(),
        );
        let has_any_boxes = !doc.state().boxes.is_empty();
        self.sync_config_side_effects(config, boxes_visible, has_boxed_desktop, has_any_boxes);
        let placements = if self.cached_placements.is_empty() {
            &doc.state().default_layouts
        } else {
            &self.cached_placements
        };
        let eff_unboxed = (self.unboxed_enabled
            || (self.native_icons_hidden_by_deskr && self.unboxed.is_active()))
            && !crate::host_adapter::is_headless_test_desktop();
        let hint = self.render.step_and_render(
            &self.manager,
            &mut self.renderer,
            &self.surface_ids,
            placements,
            &self.cached_monitors,
            doc,
            config,
            motion,
            boxes_visible,
            &self.dnd,
            &mut self.unboxed,
            eff_unboxed,
            self.native_icons_hidden_by_deskr,
            now_mono,
        );
        if std::mem::take(&mut self.render.visibility_restack_needed) {
            self.render.aux_restack_needed = false;
            self.restack_all_surfaces(doc.state());
        } else if std::mem::take(&mut self.render.aux_restack_needed) {
            self.pin_auxiliary_surfaces_bottom();
        }
        hint
    }
}
