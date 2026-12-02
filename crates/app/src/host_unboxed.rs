//! Rendered, interactive, click-through `UnboxedDesktopOverlay` surface manager.
#![cfg(windows)]

use deskr_core::brand::PRODUCT_NAME;
use deskr_core::{DesktopDocument, MonitorDescriptor, RectI32, WorkspaceState, px_to_dip};
use deskr_features::icon_viewport::{IconViewportCoordinator, UnboxedIconQuery};
use deskr_features::unboxed_items::{
    UnboxedDesktopEntry, compute_unboxed_entries, layout_unboxed_entries,
};
use deskr_platform::{
    DesktopFolders, DirectoryScanner, DragDropHost, DropEffectMask, HostInputEvent, MouseButton,
    SurfacePresentationMode,
};
use deskr_platform_windows::context_menu::show_item_context_menu;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_window::DesktopWindowConfig;
use deskr_platform_windows::filesystem::WindowsFilesystem;
use deskr_platform_windows::shell_desktop_view::{
    read_native_desktop_items, reacquire_and_open_shell_identity,
};
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    DesignTokens, FrameScene, LayoutDirection, NativeSurfaceHandle, Rect, RendererBackend,
    SurfaceConfig, UnboxedTileView, build_unboxed_overlay_scene,
};

use crate::host_dnd::HostDndCoordinator;

/// Tracks the rendered `DirectComposition` overlay displaying unboxed desktop items.
pub(crate) struct HostUnboxedState {
    surface_id: Option<u64>,
    bound_hwnd: Option<isize>,
    entries: Vec<UnboxedDesktopEntry>,
    tile_rects_dip: Vec<Rect>,
    work_area_px: RectI32,
    dpi: u32,
    hovered_idx: Option<usize>,
    selected_idx: Option<usize>,
    drag_candidate: Option<(usize, f32, f32)>,
    dirty: bool,
    last_render_ok: bool,
    scene: FrameScene,
}

impl Default for HostUnboxedState {
    fn default() -> Self {
        Self {
            surface_id: None, bound_hwnd: None, entries: Vec::new(), tile_rects_dip: Vec::new(),
            work_area_px: RectI32::new(0, 0, 0, 0), dpi: 96, hovered_idx: None,
            selected_idx: None, drag_candidate: None, dirty: false, last_render_ok: true,
            scene: FrameScene::default(),
        }
    }
}

impl HostUnboxedState {
    /// Marks the overlay dirty so its next frame redraws (e.g. after icons finish extracting).
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Returns `true` when the overlay is healthy (or has zero unboxed items to display).
    #[must_use]
    pub(crate) fn is_healthy(&self, manager: &WindowsDesktopManager) -> bool {
        if self.entries.is_empty() {
            return true;
        }
        self.last_render_ok
            && self.surface_id.is_some()
            && manager
                .unboxed_overlay()
                .is_some_and(|w| w.is_valid_and_visible())
    }

    /// Recomputes unboxed desktop items, syncs the overlay HWND + hit rects, and binds D2D surface.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sync(
        &mut self,
        manager: &mut WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        enabled: bool,
        desktop_folders: Option<&DesktopFolders>,
        desktop_root: isize,
        workspace: &WorkspaceState,
        monitors: &[MonitorDescriptor],
    ) {
        if !enabled {
            self.teardown(manager, renderer, desktop_root);
            return;
        }
        let Some(primary) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
            return;
        };
        let hit_rects_px =
            self.rebuild_entries_and_rects(desktop_folders, workspace, monitors, primary);
        let cfg = DesktopWindowConfig {
            title: "deskr_unboxed_overlay".to_owned(),
            x: primary.work_area_px.x,
            y: primary.work_area_px.y,
            width: primary.work_area_px.width.max(1),
            height: primary.work_area_px.height.max(1),
            presentation: SurfacePresentationMode::DirectComposition,
            corner_radius_px: 0,
        };
        if let Ok(Some(hwnd)) = manager.sync_unboxed_overlay(desktop_root, Some(&cfg), hit_rects_px)
        {
            self.ensure_surface(hwnd, cfg.width as u32, cfg.height as u32, self.dpi, renderer);
        } else {
            self.last_render_ok = false;
        }
        self.dirty = true;
    }

    fn rebuild_entries_and_rects(
        &mut self,
        desktop_folders: Option<&DesktopFolders>,
        workspace: &WorkspaceState,
        monitors: &[MonitorDescriptor],
        primary: &MonitorDescriptor,
    ) -> Vec<RectI32> {
        let scanned = scan_desktop_entries(desktop_folders);
        let shell_items = if crate::host_adapter::is_headless_test_desktop() {
            Vec::new()
        } else {
            read_native_desktop_items(monitors).unwrap_or_default()
        };
        let doc = DesktopDocument::from_parts(workspace.clone(), Vec::new(), 1).unwrap_or_default();
        self.entries = compute_unboxed_entries(&scanned, &shell_items, &doc);
        self.work_area_px = primary.work_area_px;
        self.dpi = primary.dpi.max(96);
        let placed = layout_unboxed_entries(&self.entries, self.work_area_px, self.dpi);
        let hit_rects_px: Vec<RectI32> = placed.iter().map(|(_, r)| *r).collect();
        self.tile_rects_dip = hit_rects_px
            .iter()
            .map(|r| {
                Rect::new(
                    px_to_dip(r.x, self.dpi),
                    px_to_dip(r.y, self.dpi),
                    px_to_dip(r.width, self.dpi),
                    px_to_dip(r.height, self.dpi),
                )
            })
            .collect();
        self.hovered_idx = self.hovered_idx.filter(|&i| i < self.entries.len());
        self.selected_idx = self.selected_idx.filter(|&i| i < self.entries.len());
        self.drag_candidate = None;
        hit_rects_px
    }

    fn teardown(
        &mut self,
        manager: &mut WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        desktop_root: isize,
    ) {
        if let Some(sid) = self.surface_id.take() {
            let _ = renderer.destroy_surface(sid);
        }
        self.bound_hwnd = None;
        self.entries.clear();
        self.tile_rects_dip.clear();
        self.hovered_idx = None;
        self.selected_idx = None;
        self.drag_candidate = None;
        self.dirty = false;
        self.last_render_ok = true;
        let _ = manager.sync_unboxed_overlay(desktop_root, None, Vec::new());
    }

    fn ensure_surface(
        &mut self,
        hwnd: isize,
        width: u32,
        height: u32,
        dpi: u32,
        renderer: &mut D2dRenderer,
    ) {
        if self.bound_hwnd == Some(hwnd)
            && let Some(sid) = self.surface_id
        {
            let _ = renderer.resize_surface(sid, width.max(1), height.max(1), dpi as f32);
            return;
        }
        if let Some(old_sid) = self.surface_id.take() {
            let _ = renderer.destroy_surface(old_sid);
        }
        let sc = SurfaceConfig {
            width: width.max(1),
            height: height.max(1),
            dpi: dpi as f32,
            premultiplied_alpha: true,
        };
        if let Ok(sid) = renderer.create_surface(NativeSurfaceHandle(hwnd), sc) {
            self.surface_id = Some(sid);
            self.bound_hwnd = Some(hwnd);
        } else {
            self.bound_hwnd = None;
            self.last_render_ok = false;
        }
    }

    /// Renders the overlay frame if dirty, returning `true` if a DComp commit is needed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_if_dirty(
        &mut self,
        enabled: bool,
        boxes_visible: bool,
        manager: &WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
    ) -> bool {
        if !enabled {
            self.last_render_ok = true;
            return false;
        }
        if let Some(win) = manager.unboxed_overlay() {
            win.set_visible(boxes_visible && !self.entries.is_empty());
        }
        if self.entries.is_empty() {
            self.dirty = false;
            self.last_render_ok = true;
            return false;
        }
        if !self.dirty {
            return false;
        }
        let Some(sid) = self.surface_id else {
            self.last_render_ok = false;
            return false;
        };
        let icon_reqs: Vec<UnboxedIconQuery> = self
            .entries
            .iter()
            .map(|e| (e.source.clone(), e.path.clone(), e.content_stamp))
            .collect();
        let bitmaps = icons.resolve_unboxed_icons(&icon_reqs, 48.0, self.dpi.max(96) as f32, renderer);
        let tiles: Vec<UnboxedTileView<'_>> = self
            .entries
            .iter()
            .zip(self.tile_rects_dip.iter())
            .zip(bitmaps.iter())
            .enumerate()
            .map(|(idx, ((entry, &rect_dip), &icon))| UnboxedTileView {
                rect_dip,
                label: &entry.display_name,
                icon,
                is_hovered: self.hovered_idx == Some(idx),
                is_selected: self.selected_idx == Some(idx),
            })
            .collect();
        let w_dip = px_to_dip(self.work_area_px.width.max(1), self.dpi.max(96));
        let h_dip = px_to_dip(self.work_area_px.height.max(1), self.dpi.max(96));
        build_unboxed_overlay_scene(w_dip, h_dip, &tiles, tokens, dir, locale, &mut self.scene);
        let ok = renderer.render_frame_deferred(sid, &self.scene).is_ok();
        self.last_render_ok = ok;
        self.dirty = false;
        ok
    }

    /// Handles pointer, double-click, drag-out, and context menu events on the unboxed overlay.
    pub(crate) fn handle_input(
        &mut self,
        ev: &HostInputEvent,
        manager: &WindowsDesktopManager,
        dnd: &mut HostDndCoordinator,
    ) {
        match *ev {
            HostInputEvent::OverlayPointerMoved { x_dip, y_dip } => {
                self.on_pointer_moved(x_dip, y_dip, dnd);
            }
            HostInputEvent::OverlayPointerLeft => {
                if self.hovered_idx.take().is_some() {
                    self.dirty = true;
                }
            }
            HostInputEvent::OverlayMouseDown {
                button,
                x_dip,
                y_dip,
                ..
            } => {
                let hit = self.hit_test_dip(x_dip, y_dip);
                if self.selected_idx != hit {
                    self.selected_idx = hit;
                    self.dirty = true;
                }
                self.drag_candidate = (button == MouseButton::Left)
                    .then_some(hit)
                    .flatten()
                    .map(|idx| (idx, x_dip, y_dip));
            }
            HostInputEvent::OverlayMouseUp { .. } => {
                self.drag_candidate = None;
            }
            HostInputEvent::OverlayDoubleClick { x_dip, y_dip } => {
                self.drag_candidate = None;
                if let Some(idx) = self.hit_test_dip(x_dip, y_dip)
                    && let Some(entry) = self.entries.get(idx)
                {
                    let fallback = (!entry.identity.is_virtual()).then_some(entry.path.as_path());
                    let _ = reacquire_and_open_shell_identity(&entry.identity, fallback);
                }
            }
            HostInputEvent::OverlayContextMenu {
                x_dip,
                y_dip,
                screen_x,
                screen_y,
            } => {
                self.on_context_menu(x_dip, y_dip, screen_x, screen_y, manager);
            }
            _ => {}
        }
    }

    fn on_pointer_moved(&mut self, x_dip: f32, y_dip: f32, dnd: &mut HostDndCoordinator) {
        let hit = self.hit_test_dip(x_dip, y_dip);
        if self.hovered_idx != hit {
            self.hovered_idx = hit;
            self.dirty = true;
        }
        if let Some((idx, sx, sy)) = self.drag_candidate {
            let dx = x_dip - sx;
            let dy = y_dip - sy;
            if dx * dx + dy * dy >= 25.0 {
                self.drag_candidate = None;
                if let Some(entry) = self.entries.get(idx)
                    && !entry.identity.is_virtual()
                {
                    let _ = dnd
                        .ole_host
                        .start_file_drag(std::slice::from_ref(&entry.path), DropEffectMask::ALL);
                    self.dirty = true;
                }
            }
        }
    }

    fn on_context_menu(
        &mut self,
        x_dip: f32,
        y_dip: f32,
        screen_x: i32,
        screen_y: i32,
        manager: &WindowsDesktopManager,
    ) {
        let Some(idx) = self.hit_test_dip(x_dip, y_dip) else {
            return;
        };
        self.selected_idx = Some(idx);
        self.dirty = true;
        let Some(entry) = self.entries.get(idx) else {
            return;
        };
        if entry.identity.is_virtual() {
            return;
        }
        let Some(win) = manager.unboxed_overlay() else {
            return;
        };
        let _ = show_item_context_menu(
            win.raw_hwnd(),
            screen_x,
            screen_y,
            std::slice::from_ref(&entry.path),
            &[],
            PRODUCT_NAME,
        );
    }

    fn hit_test_dip(&self, x_dip: f32, y_dip: f32) -> Option<usize> {
        self.tile_rects_dip.iter().position(|r| x_dip >= r.x && y_dip >= r.y && x_dip < r.right() && y_dip < r.bottom())
    }
}

fn scan_desktop_entries(desktop_folders: Option<&DesktopFolders>) -> Vec<deskr_platform::ScannedEntry> {
    let Some(f) = desktop_folders else {
        return Vec::new();
    };
    let mut out = WindowsFilesystem
        .scan_directory(&f.user_desktop, Default::default())
        .unwrap_or_default();
    if let Some(ref pub_dir) = f.public_desktop
        && let Ok(p) = WindowsFilesystem.scan_directory(pub_dir, Default::default())
    {
        out.extend(p);
    }
    out
}
