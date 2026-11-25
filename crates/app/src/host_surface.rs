//! Windows `LifecycleSurfaceAdapter` bridging `deskr-host` to `WindowsDesktopManager` and `D2dRenderer`.
#![cfg(windows)]

use std::collections::BTreeMap;

use deskr_core::{
    BoxId, BoxPlacement, DesktopDocument, MonitorDescriptor, RectI32, WorkspaceState,
    placement_to_screen_px,
};
use deskr_features::unboxed_items::{compute_unboxed_items, layout_unboxed_grid};
use deskr_host::LifecycleSurfaceAdapter;
use deskr_platform::{
    DesktopFolders, DesktopHierarchyInfo, DesktopHost, DirectoryScanner, MonitorTopologyProvider,
    PlatformError, SurfacePresentationMode,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_session::set_efficiency_mode;
use deskr_platform_windows::desktop_window::DesktopWindowConfig;
use deskr_platform_windows::filesystem::WindowsFilesystem;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{NativeSurfaceHandle, RendererBackend, SurfaceConfig};

pub(crate) struct WindowsSurfaceAdapter {
    pub(crate) host: WindowsDesktopHost,
    pub(crate) manager: WindowsDesktopManager,
    pub(crate) renderer: D2dRenderer,
    pub(crate) surface_ids: BTreeMap<BoxId, u64>,
    pub(crate) hwnd_to_box: BTreeMap<isize, BoxId>,
    pub(crate) unboxed_enabled: bool,
    pub(crate) desktop_folders: Option<DesktopFolders>,
}

impl WindowsSurfaceAdapter {
    pub(crate) fn sync_initial_surfaces(
        &mut self,
        desktop_root: isize,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) {
        let specs = build_window_specs(workspace, placements, monitors);
        if let Ok(created) = self.manager.sync_boxes(desktop_root, &specs) {
            for box_id in created {
                self.ensure_d2d_surface(box_id, &specs);
            }
        }
        self.sync_unboxed(desktop_root, workspace, monitors);
    }

    fn ensure_d2d_surface(&mut self, box_id: BoxId, specs: &[(BoxId, DesktopWindowConfig)]) {
        let Some(win) = self.manager.get(box_id) else {
            return;
        };
        let Some((_, cfg)) = specs.iter().find(|(id, _)| *id == box_id) else {
            return;
        };
        let hwnd = win.raw_hwnd();
        self.hwnd_to_box.insert(hwnd, box_id);
        let sc = SurfaceConfig {
            width: cfg.width.max(1) as u32,
            height: cfg.height.max(1) as u32,
            dpi: win.current_dpi().max(96) as f32,
            premultiplied_alpha: true,
        };
        if let Ok(sid) = self.renderer.create_surface(NativeSurfaceHandle(hwnd), sc) {
            self.surface_ids.insert(box_id, sid);
        }
    }

    fn sync_unboxed(
        &mut self,
        desktop_root: isize,
        workspace: &WorkspaceState,
        monitors: &[MonitorDescriptor],
    ) {
        if !self.unboxed_enabled {
            let _ = self
                .manager
                .sync_unboxed_overlay(desktop_root, None, Vec::new());
            return;
        }
        let Some(primary) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
            return;
        };
        let mut entries = Vec::new();
        if let Some(ref folders) = self.desktop_folders {
            let scanner = WindowsFilesystem;
            if let Ok(u) = scanner.scan_directory(&folders.user_desktop, Default::default()) {
                entries.extend(u);
            }
            if let Some(ref pub_dir) = folders.public_desktop
                && let Ok(p) = scanner.scan_directory(pub_dir, Default::default())
            {
                entries.extend(p);
            }
        }
        let doc = DesktopDocument::from_parts(workspace.clone(), Vec::new(), 1).unwrap_or_default();
        let unboxed = compute_unboxed_items(&entries, &doc);
        let rects: Vec<RectI32> = layout_unboxed_grid(&unboxed, primary.work_area_px, primary.dpi)
            .into_iter()
            .map(|(_, r)| r)
            .collect();
        let cfg = DesktopWindowConfig {
            title: "deskr_unboxed_overlay".to_owned(),
            x: primary.work_area_px.x,
            y: primary.work_area_px.y,
            width: primary.work_area_px.width.max(1),
            height: primary.work_area_px.height.max(1),
            presentation: SurfacePresentationMode::DirectComposition,
            corner_radius_px: 0,
        };
        let _ = self
            .manager
            .sync_unboxed_overlay(desktop_root, Some(&cfg), rects);
    }
}

impl LifecycleSurfaceAdapter for WindowsSurfaceAdapter {
    fn detect_hierarchy(&self) -> Result<DesktopHierarchyInfo, PlatformError> {
        self.host.detect_desktop_hierarchy()
    }

    fn enumerate_monitors(&self) -> Result<Vec<MonitorDescriptor>, PlatformError> {
        self.host.enumerate_monitors()
    }

    fn set_desktop_icons_visible(&mut self, visible: bool) -> Result<(), PlatformError> {
        self.host.set_desktop_icons_visible(visible)
    }

    fn reattach_or_recreate_boxes(
        &mut self,
        desktop_root_hwnd: isize,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError> {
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
        self.sync_unboxed(desktop_root_hwnd, workspace, monitors);
        Ok(())
    }

    fn apply_placements(
        &mut self,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        let Some(fallback) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
            return Ok(());
        };
        for (&box_id, pl) in placements {
            let mon = monitors
                .iter()
                .find(|m| m.stable_id == pl.monitor_id)
                .unwrap_or(fallback);
            let (x, y, w, h) = placement_to_screen_px(pl, mon);
            self.manager.reposition_px(box_id, x, y, w, h)?;
            if let Some(&sid) = self.surface_ids.get(&box_id) {
                let _ =
                    self.renderer
                        .resize_surface(sid, w as u32, h as u32, mon.dpi.max(96) as f32);
            }
        }
        let _ = self.renderer.commit_batch();
        Ok(())
    }

    fn resize_box_dpi(
        &mut self,
        hwnd: isize,
        dpi: u32,
        rect_px: RectI32,
    ) -> Result<(), PlatformError> {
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
        }
        Ok(())
    }

    fn verify_z_order(&mut self, progman_hwnd: isize) -> Result<(), PlatformError> {
        self.manager.verify_z_order_all(progman_hwnd)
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
        self.unboxed_enabled = unboxed_enabled;
        let specs = build_window_specs(workspace, placements, monitors);
        let desired_ids: std::collections::BTreeSet<BoxId> =
            specs.iter().map(|(id, _)| *id).collect();
        let stale: Vec<BoxId> = self
            .surface_ids
            .keys()
            .copied()
            .filter(|id| !desired_ids.contains(id))
            .collect();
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
        self.sync_unboxed(desktop_root_hwnd, workspace, monitors);
        Ok(())
    }
}

fn build_window_specs(
    workspace: &WorkspaceState,
    placements: &BTreeMap<BoxId, BoxPlacement>,
    monitors: &[MonitorDescriptor],
) -> Vec<(BoxId, DesktopWindowConfig)> {
    let Some(fallback) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
        return Vec::new();
    };
    workspace
        .boxes
        .iter()
        .filter_map(|b| {
            let pl = placements.get(&b.id)?;
            let mon = monitors
                .iter()
                .find(|m| m.stable_id == pl.monitor_id)
                .unwrap_or(fallback);
            let (x, y, width, height) = placement_to_screen_px(pl, mon);
            Some((
                b.id,
                DesktopWindowConfig {
                    title: format!("deskr_box_{}", b.id.0),
                    x,
                    y,
                    width,
                    height,
                    presentation: SurfacePresentationMode::DirectComposition,
                    corner_radius_px: 12,
                },
            ))
        })
        .collect()
}
