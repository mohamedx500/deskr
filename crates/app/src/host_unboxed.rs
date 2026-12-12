//! Rendered, interactive `UnboxedDesktopOverlay` surface manager with marquee & multi-select.
#![cfg(windows)]

#[path = "host_unboxed_input.rs"]
mod input;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use deskr_core::{
    DesktopDocument, DesktopIconStyleConfig, MonitorDescriptor, RectI32, WorkspaceState, px_to_dip,
};
use deskr_features::icon_viewport::{IconViewportCoordinator, UnboxedIconQuery};
use deskr_features::store::RedbStore;
use deskr_features::unboxed_grid::{DesktopGridSpec, reconcile_unboxed_layout, stable_identity_key};
use deskr_features::unboxed_items::{UnboxedDesktopEntry, compute_unboxed_entries};
use deskr_platform::{DesktopFolders, DirectoryScanner, SurfacePresentationMode};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_window::DesktopWindowConfig;
use deskr_platform_windows::filesystem::WindowsFilesystem;
use deskr_platform_windows::shell_desktop_view::read_native_desktop_items;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    DesignTokens, FrameScene, LayoutDirection, NativeSurfaceHandle, Rect, RendererBackend,
    SurfaceConfig, UnboxedTileView, build_unboxed_overlay_scene_styled,
};

use crate::host_unboxed_drag::{
    ExternalBoxDragPreview, UnboxedDragState, UnboxedMarqueeState, build_active_drag_ghost,
    rect_px_to_dip,
};

/// Outcome returned from [`HostUnboxedState::handle_input`] to the host input dispatcher.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct UnboxedInputResult {
    pub(crate) doc_changed: bool,
    pub(crate) positions_changed: bool,
    pub(crate) empty_double_click: bool,
    pub(crate) empty_context_menu: Option<(i32, i32)>,
}

/// Tracks the rendered `DirectComposition` overlay displaying unboxed desktop items.
pub(crate) struct HostUnboxedState {
    surface_id: Option<u64>,
    bound_hwnd: Option<isize>,
    pub(super) entries: Vec<UnboxedDesktopEntry>,
    pub(super) cached_shell_items: Vec<deskr_core::JournaledDesktopItem>,
    pub(super) saved_positions: BTreeMap<String, (i32, i32)>,
    pub(super) positions_dirty: Cell<bool>,
    pub(super) grid: Option<DesktopGridSpec>,
    pub(super) tile_rects_px: Vec<RectI32>,
    pub(super) tile_rects_dip: Vec<Rect>,
    pub(super) work_area_px: RectI32,
    pub(super) dpi: u32,
    pub(super) hovered_idx: Option<usize>,
    pub(super) selected_keys: BTreeSet<String>,
    pub(super) selection_anchor_key: Option<String>,
    pub(super) drag: Option<UnboxedDragState>,
    pub(super) marquee: Option<UnboxedMarqueeState>,
    external_drag: Option<ExternalBoxDragPreview>,
    pub(super) dirty: bool,
    last_render_ok: bool,
    scene: FrameScene,
}

impl Default for HostUnboxedState {
    fn default() -> Self {
        Self::with_initial_state(BTreeMap::new(), Vec::new())
    }
}

impl HostUnboxedState {
    /// Initializes unboxed overlay state with persisted coordinates and pre-hide native Explorer items.
    pub(crate) fn with_initial_state(
        saved_positions: BTreeMap<String, (i32, i32)>,
        cached_shell_items: Vec<deskr_core::JournaledDesktopItem>,
    ) -> Self {
        Self {
            surface_id: None,
            bound_hwnd: None,
            entries: Vec::new(),
            cached_shell_items,
            saved_positions,
            positions_dirty: Cell::new(false),
            grid: None,
            tile_rects_px: Vec::new(),
            tile_rects_dip: Vec::new(),
            work_area_px: RectI32::new(0, 0, 0, 0),
            dpi: 96,
            hovered_idx: None,
            selected_keys: BTreeSet::new(),
            selection_anchor_key: None,
            drag: None,
            marquee: None,
            external_drag: None,
            dirty: false,
            last_render_ok: true,
            scene: FrameScene::default(),
        }
    }

    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub(crate) fn dragged_screen_px(&self) -> Option<(i32, i32)> {
        self.drag.as_ref().filter(|d| d.active).and_then(|d| d.screen_px)
    }

    pub(crate) fn has_dirty_positions(&self) -> bool {
        self.positions_dirty.get()
    }

    pub(crate) fn save_positions_if_dirty(&self, store: &RedbStore) {
        if self.positions_dirty.replace(false) {
            let _ = store.save_unboxed_positions(&self.saved_positions);
        }
    }

    pub(crate) fn work_area_and_dpi(&self) -> (RectI32, u32) {
        (self.work_area_px, self.dpi)
    }

    /// Returns the active native-matched desktop grid spec (or computes one from fallback metrics).
    pub(crate) fn active_grid(&self, fallback_wa: RectI32, fallback_dpi: u32) -> DesktopGridSpec {
        if let Some(g) = self.grid {
            return g;
        }
        let wa = if self.work_area_px.width > 0 && self.work_area_px.height > 0 {
            self.work_area_px
        } else {
            fallback_wa
        };
        let dpi = if self.work_area_px.width > 0 { self.dpi } else { fallback_dpi }.max(96);
        let samples = self.native_position_samples();
        DesktopGridSpec::from_native_positions(wa, dpi, &samples)
    }

    fn native_position_samples(&self) -> Vec<(i32, i32)> {
        let mut samples: Vec<(i32, i32)> = self
            .cached_shell_items
            .iter()
            .filter_map(|s| s.original_pos_px)
            .collect();
        if samples.len() < 2 {
            samples.extend(self.saved_positions.values().copied());
        }
        samples
    }

    pub(crate) fn tile_rects_px(&self) -> &[RectI32] {
        &self.tile_rects_px
    }

    #[cfg(test)]
    pub(crate) fn saved_positions(&self) -> &BTreeMap<String, (i32, i32)> {
        &self.saved_positions
    }

    pub(crate) fn set_external_drag_preview(&mut self, preview: Option<ExternalBoxDragPreview>) {
        self.external_drag = preview;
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
            && manager.unboxed_overlay().is_some_and(|w| w.is_valid_and_visible())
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
        if self.cached_shell_items.is_empty()
            && !crate::host_adapter::is_headless_test_desktop()
            && let Ok(live_shell) = read_native_desktop_items(monitors)
            && !live_shell.is_empty()
        {
            self.cached_shell_items = live_shell;
        }
        let doc = DesktopDocument::from_parts(workspace.clone(), Vec::new(), 1).unwrap_or_default();
        self.entries = compute_unboxed_entries(&scanned, &self.cached_shell_items, &doc);
        self.work_area_px = primary.work_area_px;
        self.dpi = primary.dpi.max(96);
        let samples = self.native_position_samples();
        let grid = DesktopGridSpec::from_native_positions(self.work_area_px, self.dpi, &samples);
        self.grid = Some(grid);
        let (placed, mutated) =
            reconcile_unboxed_layout(&self.entries, &mut self.saved_positions, &grid);
        if mutated {
            self.positions_dirty.set(true);
        }
        self.tile_rects_px = placed.iter().map(|(_, r)| *r).collect();
        self.tile_rects_dip = self.tile_rects_px.iter().map(|r| rect_px_to_dip(*r, self.dpi)).collect();
        self.hovered_idx = self.hovered_idx.filter(|&i| i < self.entries.len());
        let live_keys: BTreeSet<String> = self
            .entries
            .iter()
            .map(|e| stable_identity_key(&e.identity))
            .collect();
        self.selected_keys.retain(|k| live_keys.contains(k));
        self.drag = None;
        self.marquee = None;
        self.tile_rects_px.clone()
    }

    fn teardown(&mut self, manager: &mut WindowsDesktopManager, renderer: &mut D2dRenderer, desktop_root: isize) {
        if let Some(sid) = self.surface_id.take() {
            let _ = renderer.destroy_surface(sid);
        }
        self.bound_hwnd = None;
        self.entries.clear();
        self.tile_rects_px.clear();
        self.tile_rects_dip.clear();
        self.hovered_idx = None;
        self.selected_keys.clear();
        self.selection_anchor_key = None;
        self.drag = None;
        self.marquee = None;
        self.external_drag = None;
        self.dirty = false;
        self.last_render_ok = true;
        let _ = manager.sync_unboxed_overlay(desktop_root, None, Vec::new());
    }

    fn ensure_surface(&mut self, hwnd: isize, width: u32, height: u32, dpi: u32, renderer: &mut D2dRenderer) {
        if self.bound_hwnd == Some(hwnd)
            && let Some(sid) = self.surface_id
        {
            let _ = renderer.resize_surface(sid, width.max(1), height.max(1), dpi as f32);
            return;
        }
        if let Some(old_sid) = self.surface_id.take() {
            let _ = renderer.destroy_surface(old_sid);
        }
        let sc = SurfaceConfig { width: width.max(1), height: height.max(1), dpi: dpi as f32, premultiplied_alpha: true };
        if let Ok(sid) = renderer.create_surface(NativeSurfaceHandle(hwnd), sc) {
            self.surface_id = Some(sid);
            self.bound_hwnd = Some(hwnd);
        } else {
            self.bound_hwnd = None;
            self.last_render_ok = false;
        }
    }

    /// Renders the overlay frame if dirty, returning `(dcomp_drew, became_visible)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_if_dirty(
        &mut self,
        enabled: bool,
        boxes_visible: bool,
        manager: &WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
        icon_style: &DesktopIconStyleConfig,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
    ) -> (bool, bool) {
        if !enabled {
            self.last_render_ok = true;
            return (false, false);
        }
        let has_content = !self.entries.is_empty()
            || self.external_drag.is_some()
            || self.marquee.as_ref().is_some_and(|m| m.active);
        let want_vis = boxes_visible && has_content;
        let became_visible = manager.unboxed_overlay().is_some_and(|w| w.set_visible(want_vis) && want_vis);
        if !has_content || !self.dirty {
            self.last_render_ok = true;
            self.dirty = false;
            return (false, became_visible);
        }
        let Some(sid) = self.surface_id else {
            self.last_render_ok = false;
            return (false, became_visible);
        };
        let ok = self.draw_overlay_scene(sid, renderer, icons, icon_style, tokens, dir, locale);
        self.last_render_ok = ok;
        self.dirty = false;
        (ok, became_visible)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_overlay_scene(
        &mut self,
        sid: u64,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
        icon_style: &DesktopIconStyleConfig,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
    ) -> bool {
        let dpi_f = self.dpi.max(96) as f32;
        let icon_reqs: Vec<UnboxedIconQuery> = self
            .entries
            .iter()
            .map(|e| (e.source.clone(), e.path.clone(), e.content_stamp))
            .collect();
        let bitmaps = icons.resolve_unboxed_icons(&icon_reqs, 48.0, dpi_f, renderer);
        let ext_icon = self.external_drag.as_ref().and_then(|ext| {
            let q = [(ext.source.clone(), ext.path.clone(), ext.content_stamp)];
            icons.resolve_unboxed_icons(&q, 48.0, dpi_f, renderer).into_iter().next().flatten()
        });
        let drag_active = self.drag.as_ref().is_some_and(|d| d.active);
        let marquee_rect = self.marquee.as_ref().filter(|m| m.active).map(UnboxedMarqueeState::rect_dip);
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
                is_hovered: self.hovered_idx == Some(idx) && !drag_active && marquee_rect.is_none(),
                is_selected: self.selected_keys.contains(&stable_identity_key(&entry.identity)),
                is_drag_source: drag_active && self.drag.as_ref().is_some_and(|d| d.contains_idx(idx)),
            })
            .collect();
        let ghost = build_active_drag_ghost(
            self.drag.as_ref(), self.external_drag.as_ref(), &self.entries,
            &self.tile_rects_dip, &bitmaps, ext_icon,
        );
        let w_dip = px_to_dip(self.work_area_px.width.max(1), self.dpi.max(96));
        let h_dip = px_to_dip(self.work_area_px.height.max(1), self.dpi.max(96));
        build_unboxed_overlay_scene_styled(
            w_dip, h_dip, &tiles, ghost.as_ref(), marquee_rect, icon_style, tokens, dir, locale,
            &mut self.scene,
        );
        renderer.render_frame_deferred(sid, &self.scene).is_ok()
    }

    pub(super) fn hit_test_dip(&self, x_dip: f32, y_dip: f32) -> Option<usize> {
        self.tile_rects_dip.iter().position(|r| x_dip >= r.x && y_dip >= r.y && x_dip < r.right() && y_dip < r.bottom())
    }
}

fn scan_desktop_entries(desktop_folders: Option<&DesktopFolders>) -> Vec<deskr_platform::ScannedEntry> {
    let Some(f) = desktop_folders else { return Vec::new(); };
    let mut out = WindowsFilesystem.scan_directory(&f.user_desktop, Default::default()).unwrap_or_default();
    if let Some(ref pub_dir) = f.public_desktop
        && let Ok(p) = WindowsFilesystem.scan_directory(pub_dir, Default::default())
    {
        out.extend(p);
    }
    out
}
