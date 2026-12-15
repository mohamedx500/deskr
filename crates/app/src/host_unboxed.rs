//! Rendered, interactive `UnboxedDesktopOverlay` surface manager with marquee & multi-select.
#![cfg(windows)]

#[path = "host_unboxed_cover.rs"]
mod cover;
#[path = "host_unboxed_gestures.rs"]
mod gestures;
#[path = "host_unboxed_input.rs"]
mod input;
#[path = "host_unboxed_render.rs"]
mod render;
#[path = "host_unboxed_sync.rs"]
pub(crate) mod sync_live;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use deskr_core::{DesktopDocument, MonitorDescriptor, RectI32, WorkspaceState};
use deskr_features::store::RedbStore;
use deskr_features::unboxed_grid::{
    DesktopGridSpec, reconcile_unboxed_layout, stable_identity_key,
};
use deskr_features::unboxed_items::{UnboxedDesktopEntry, compute_unboxed_entries};
use deskr_platform::{DesktopFolders, SurfacePresentationMode};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_window::DesktopWindowConfig;
use deskr_platform_windows::shell_desktop_view::{
    NativeDesktopMetrics, read_native_desktop_items, read_native_desktop_metrics,
};
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{FrameScene, NativeSurfaceHandle, Rect, RendererBackend, SurfaceConfig};

use crate::host_unboxed_drag::{
    ExternalBoxDragPreview, UnboxedDragState, UnboxedMarqueeState, rect_px_to_dip,
};

/// Outcome returned from [`HostUnboxedState::handle_input`] to the host input dispatcher.
#[derive(Debug, Clone, Default)]
pub(crate) struct UnboxedInputResult {
    pub(crate) doc_changed: bool,
    pub(crate) dirty_box: Option<deskr_core::BoxId>,
    pub(crate) positions_changed: bool,
    pub(crate) empty_double_click: bool,
    pub(crate) empty_context_menu: Option<(i32, i32)>,
    pub(crate) start_ole_drag: Option<(
        Vec<crate::host_unboxed_drag::DraggedUnboxedItem>,
        Vec<std::path::PathBuf>,
    )>,
}

/// Tracks the rendered `DirectComposition` overlay displaying unboxed desktop items.
pub(crate) struct HostUnboxedState {
    surface_id: Option<u64>,
    bound_hwnd: Option<isize>,
    pub(super) entries: Vec<UnboxedDesktopEntry>,
    pub(super) cached_shell_items: Vec<deskr_core::JournaledDesktopItem>,
    pub(super) saved_positions: BTreeMap<String, (i32, i32)>,
    pub(super) suppressed_hidden_keys: BTreeSet<String>,
    pub(super) pending_native_positions: Vec<(deskr_core::ShellItemIdentity, (i32, i32))>,
    pub(super) active: bool,
    pub(super) positions_dirty: Cell<bool>,
    pub(super) grid: Option<DesktopGridSpec>,
    pub(super) native_metrics: NativeDesktopMetrics,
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
    cover: cover::OverlayCoverState,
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
            suppressed_hidden_keys: BTreeSet::new(),
            pending_native_positions: Vec::new(),
            active: false,
            positions_dirty: Cell::new(false),
            grid: None,
            native_metrics: NativeDesktopMetrics::default(),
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
            cover: cover::OverlayCoverState::default(),
            dirty: false,
            last_render_ok: true,
            scene: FrameScene::default(),
        }
    }

    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active || self.surface_id.is_some()
    }

    pub(crate) fn teardown_now(
        &mut self,
        manager: &mut WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        desktop_root: isize,
    ) {
        self.teardown(manager, renderer, desktop_root);
    }

    pub(crate) fn dragged_screen_px(&self) -> Option<(i32, i32)> {
        self.drag
            .as_ref()
            .filter(|d| d.active)
            .and_then(|d| d.screen_px)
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

    #[cfg(test)]
    pub(crate) fn saved_positions(&self) -> &BTreeMap<String, (i32, i32)> {
        &self.saved_positions
    }

    pub(crate) fn set_external_drag_preview(&mut self, preview: Option<ExternalBoxDragPreview>) {
        self.external_drag = preview;
        self.dirty = true;
    }

    /// Returns `true` when the overlay is ready to replace `SHELLDLL_DefView` (or has zero unboxed items).
    #[must_use]
    pub(crate) fn is_healthy(
        &self,
        manager: &WindowsDesktopManager,
        native_icons_hidden: bool,
    ) -> bool {
        if self.entries.is_empty() {
            return true;
        }
        let surface_ok = self.last_render_ok && self.surface_id.is_some();
        if !native_icons_hidden {
            return surface_ok
                && self.cover.warmup_ready
                && manager
                    .unboxed_overlay()
                    .is_some_and(|w| w.is_valid_window());
        }
        surface_ok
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
        if let Ok(Some(hwnd)) = manager.sync_unboxed_overlay_with_visibility(
            desktop_root,
            Some(&cfg),
            hit_rects_px,
            false,
        ) {
            self.ensure_surface(
                hwnd,
                cfg.width as u32,
                cfg.height as u32,
                self.dpi,
                renderer,
            );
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
        let scanned = sync_live::scan_desktop_entries(desktop_folders);
        let entering_overlay = !self.active;
        self.refresh_live_shell_if_needed(&scanned, entering_overlay, workspace, monitors, primary);
        self.active = true;
        let doc = DesktopDocument::from_parts(workspace.clone(), Vec::new(), 1).unwrap_or_default();
        self.entries = compute_unboxed_entries(&scanned, &self.cached_shell_items, &doc);
        sync_live::retain_visible_unboxed_entries(
            &mut self.entries,
            &self.suppressed_hidden_keys,
            monitors,
        );
        self.work_area_px = primary.work_area_px;
        self.dpi = primary.dpi.max(96);
        let samples = self.native_position_samples();
        let grid = DesktopGridSpec::from_native_metrics(
            self.work_area_px,
            self.dpi,
            self.native_metrics.icon_size_px,
            self.native_metrics.spacing_px,
            &samples,
        );
        self.grid = Some(grid);
        if entering_overlay {
            self.cover.begin_warmup(!self.entries.is_empty());
            tracing::debug!(
                metrics = ?self.native_metrics,
                ?grid,
                items = self.entries.len(),
                "UnboxedDesktopOverlay activated with live Explorer metrics"
            );
        }
        let (placed, mutated) =
            reconcile_unboxed_layout(&self.entries, &mut self.saved_positions, &grid);
        if mutated {
            self.positions_dirty.set(true);
        }
        self.tile_rects_px = placed.iter().map(|(_, r)| *r).collect();
        self.tile_rects_dip = self
            .tile_rects_px
            .iter()
            .map(|r| rect_px_to_dip(*r, self.dpi))
            .collect();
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

    fn refresh_live_shell_if_needed(
        &mut self,
        scanned: &[deskr_platform::ScannedEntry],
        entering_overlay: bool,
        workspace: &WorkspaceState,
        monitors: &[MonitorDescriptor],
        primary: &MonitorDescriptor,
    ) {
        if crate::host_adapter::is_headless_test_desktop() {
            return;
        }
        let next_dpi = primary.dpi.max(96);
        if entering_overlay || next_dpi != self.dpi || self.native_metrics.spacing_px.is_none() {
            self.native_metrics = read_native_desktop_metrics(next_dpi);
        }
        if (entering_overlay || self.cached_shell_items.is_empty())
            && let Ok(live_shell) = read_native_desktop_items(monitors)
            && !live_shell.is_empty()
        {
            self.cached_shell_items = live_shell;
            if entering_overlay {
                self.suppressed_hidden_keys = sync_live::reconcile_live_shell_activation(
                    scanned,
                    &self.cached_shell_items,
                    workspace,
                    monitors,
                    &mut self.saved_positions,
                );
            }
        }
    }

    fn teardown(
        &mut self,
        manager: &mut WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        desktop_root: isize,
    ) {
        self.release_cover_bitmap(renderer);
        self.cover.reset();
        if let Some(sid) = self.surface_id.take() {
            let _ = renderer.destroy_surface(sid);
        }
        self.bound_hwnd = None;
        self.active = false;
        self.suppressed_hidden_keys.clear();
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

    pub(super) fn hit_test_dip(&self, x_dip: f32, y_dip: f32) -> Option<usize> {
        self.tile_rects_dip
            .iter()
            .position(|r| x_dip >= r.x && y_dip >= r.y && x_dip < r.right() && y_dip < r.bottom())
    }
}
