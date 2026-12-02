//! Marquee selection, multi-icon drag-to-reposition, and Box-drop helpers for `UnboxedDesktopOverlay`.
#![cfg(windows)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use deskr_core::{
    BoxId, BoxPlacement, DesktopDocument, IconSourceKey, ItemKind, ItemMetadata, ItemObservation,
    MonitorDescriptor, RectI32, ShellItemIdentity, TabSource, dip_to_px, placement_to_screen_px,
    px_to_dip,
};
use deskr_features::unboxed_grid::{DesktopGridSpec, record_saved_position, stable_identity_key};
use deskr_features::unboxed_items::UnboxedDesktopEntry;
use deskr_platform::{DirectoryScanner, IconProvider, ScanOptions};
use deskr_platform_windows::filesystem::WindowsFilesystem;
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_ui_kit::{BitmapId, Rect, UnboxedDragGhost};

/// Squared DIP movement threshold (`4 DIP`) distinguishing click from drag/marquee on desktop.
pub(crate) const UNBOXED_DRAG_THRESHOLD_SQ: f32 = 16.0;

/// Active rubber-band marquee selection started on empty desktop space.
#[derive(Debug, Clone)]
pub(crate) struct UnboxedMarqueeState {
    pub(crate) start_x_dip: f32,
    pub(crate) start_y_dip: f32,
    pub(crate) cur_x_dip: f32,
    pub(crate) cur_y_dip: f32,
    pub(crate) active: bool,
    pub(crate) ctrl_held: bool,
    pub(crate) shift_held: bool,
    pub(crate) base_selected_keys: BTreeSet<String>,
}

impl UnboxedMarqueeState {
    pub(crate) fn pending(
        x_dip: f32,
        y_dip: f32,
        ctrl_held: bool,
        shift_held: bool,
        base_selected_keys: BTreeSet<String>,
    ) -> Self {
        Self {
            start_x_dip: x_dip, start_y_dip: y_dip, cur_x_dip: x_dip, cur_y_dip: y_dip,
            active: false, ctrl_held, shift_held, base_selected_keys,
        }
    }

    #[must_use]
    pub(crate) fn rect_dip(&self) -> Rect {
        Rect::new(
            self.start_x_dip.min(self.cur_x_dip),
            self.start_y_dip.min(self.cur_y_dip),
            (self.cur_x_dip - self.start_x_dip).abs(),
            (self.cur_y_dip - self.start_y_dip).abs(),
        )
    }
}

/// Single icon participating in a multi-icon desktop drag with its grid offset from the anchor.
#[derive(Debug, Clone)]
pub(crate) struct DraggedUnboxedItem {
    pub(crate) entry_idx: usize,
    pub(crate) identity: ShellItemIdentity,
    pub(crate) rel_col: isize,
    pub(crate) rel_row: isize,
}

/// Active left-button drag gesture initiated on one or more selected unboxed desktop icons.
#[derive(Debug, Clone)]
pub(crate) struct UnboxedDragState {
    pub(crate) anchor_idx: usize,
    pub(crate) items: Vec<DraggedUnboxedItem>,
    pub(crate) start_x_dip: f32,
    pub(crate) start_y_dip: f32,
    pub(crate) grab_offset_x: f32,
    pub(crate) grab_offset_y: f32,
    pub(crate) cur_x_dip: f32,
    pub(crate) cur_y_dip: f32,
    pub(crate) screen_px: Option<(i32, i32)>,
    pub(crate) active: bool,
    pub(crate) collapse_on_click_up: bool,
    pub(crate) target_cells_dip: Vec<Rect>,
}

impl UnboxedDragState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pending_multi(
        anchor_idx: usize,
        selected_indices: &[usize],
        entries: &[UnboxedDesktopEntry],
        tile_rects_px: &[RectI32],
        x_dip: f32,
        y_dip: f32,
        screen_px: Option<(i32, i32)>,
        tile_rect: Rect,
        grid: &DesktopGridSpec,
        collapse_on_click_up: bool,
    ) -> Self {
        let anchor_cell = tile_rects_px.get(anchor_idx).map_or((0, 0), |r| {
            grid.screen_px_to_cell(grid.work_area_px.x + r.x, grid.work_area_px.y + r.y)
        });
        let mut items = Vec::with_capacity(selected_indices.len().max(1));
        if let Some(anchor) = entries.get(anchor_idx) {
            items.push(DraggedUnboxedItem {
                entry_idx: anchor_idx, identity: anchor.identity.clone(), rel_col: 0, rel_row: 0,
            });
        }
        for &idx in selected_indices {
            if idx != anchor_idx && let (Some(entry), Some(r)) = (entries.get(idx), tile_rects_px.get(idx)) {
                let cell = grid.screen_px_to_cell(grid.work_area_px.x + r.x, grid.work_area_px.y + r.y);
                items.push(DraggedUnboxedItem {
                    entry_idx: idx,
                    identity: entry.identity.clone(),
                    rel_col: cell.0 as isize - anchor_cell.0 as isize,
                    rel_row: cell.1 as isize - anchor_cell.1 as isize,
                });
            }
        }
        Self {
            anchor_idx, items, start_x_dip: x_dip, start_y_dip: y_dip,
            grab_offset_x: (x_dip - tile_rect.x).clamp(0.0, tile_rect.width.max(1.0)),
            grab_offset_y: (y_dip - tile_rect.y).clamp(0.0, tile_rect.height.max(1.0)),
            cur_x_dip: x_dip, cur_y_dip: y_dip, screen_px, active: false, collapse_on_click_up,
            target_cells_dip: Vec::new(),
        }
    }

    #[must_use]
    pub(crate) fn contains_idx(&self, idx: usize) -> bool {
        self.items.iter().any(|it| it.entry_idx == idx)
    }
}

/// Floating ghost rendered on `UnboxedDesktopOverlay` while dragging item(s) OUT of a Box.
#[derive(Debug, Clone)]
pub(crate) struct ExternalBoxDragPreview {
    pub(crate) label: String,
    pub(crate) source: IconSourceKey,
    pub(crate) path: PathBuf,
    pub(crate) content_stamp: Option<(u64, u64)>,
    pub(crate) cursor_local_dip: (f32, f32),
    pub(crate) target_cells_dip: Vec<Rect>,
    pub(crate) item_count: usize,
}

/// Computes the live selected identity keys for a marquee selection rectangle.
#[must_use]
pub(crate) fn apply_marquee_selection(
    marquee_rect: Rect,
    entries: &[UnboxedDesktopEntry],
    tile_rects_dip: &[Rect],
    base_selected: &BTreeSet<String>,
    ctrl_held: bool,
    shift_held: bool,
) -> BTreeSet<String> {
    let mut hits = BTreeSet::new();
    for (entry, &rect) in entries.iter().zip(tile_rects_dip.iter()) {
        if marquee_rect.intersect(rect).is_some() {
            hits.insert(stable_identity_key(&entry.identity));
        }
    }
    if ctrl_held {
        base_selected.symmetric_difference(&hits).cloned().collect()
    } else if shift_held {
        base_selected.union(&hits).cloned().collect()
    } else {
        hits
    }
}

/// Converts a physical pixel rectangle into overlay-local DIPs.
#[must_use]
pub(crate) fn rect_px_to_dip(r: RectI32, dpi: u32) -> Rect {
    let eff = dpi.max(96);
    Rect::new(px_to_dip(r.x, eff), px_to_dip(r.y, eff), px_to_dip(r.width, eff), px_to_dip(r.height, eff))
}

/// Hit-tests `screen_px` against visible Boxes (topmost first), honoring rolled-up heights.
#[must_use]
pub(crate) fn resolve_box_at_screen_px(
    screen_px: (i32, i32),
    doc: &DesktopDocument,
    cached_placements: &BTreeMap<BoxId, BoxPlacement>,
    monitors: &[MonitorDescriptor],
    boxes_visible: bool,
) -> Option<BoxId> {
    if !boxes_visible {
        return None;
    }
    let fallback = monitors.iter().find(|m| m.is_primary).or(monitors.first())?;
    let (sx, sy) = screen_px;
    for dbox in doc.state().boxes.iter().rev() {
        let Some(pl) = cached_placements.get(&dbox.id).or_else(|| doc.state().default_layouts.get(&dbox.id)) else {
            continue;
        };
        if !pl.visible {
            continue;
        }
        let mon = monitors.iter().find(|m| m.stable_id == pl.monitor_id).unwrap_or(fallback);
        let (x, y, w, full_h) = placement_to_screen_px(pl, mon);
        let h = if pl.rolled_up { dip_to_px(36.0, mon.dpi.max(96)).min(full_h) } else { full_h };
        if sx >= x && sy >= y && sx < x + w && sy < y + h {
            return Some(dbox.id);
        }
    }
    None
}

/// Collects occupied desktop grid cells from current overlay-local pixel rects excluding `excluded`.
#[must_use]
pub(crate) fn occupied_cells_from_rects_excluding(
    tile_rects_px: &[RectI32],
    excluded: &BTreeSet<usize>,
    grid: &DesktopGridSpec,
) -> BTreeSet<(usize, usize)> {
    let mut occupied = BTreeSet::new();
    for (idx, r) in tile_rects_px.iter().enumerate() {
        if excluded.contains(&idx) {
            continue;
        }
        occupied.insert(grid.screen_px_to_cell(grid.work_area_px.x + r.x, grid.work_area_px.y + r.y));
    }
    occupied
}

/// Collects occupied desktop grid cells from current overlay-local pixel rectangles.
#[must_use]
pub(crate) fn occupied_cells_from_rects(
    tile_rects_px: &[RectI32],
    exclude_idx: Option<usize>,
    grid: &DesktopGridSpec,
) -> BTreeSet<(usize, usize)> {
    let excluded: BTreeSet<usize> = exclude_idx.into_iter().collect();
    occupied_cells_from_rects_excluding(tile_rects_px, &excluded, grid)
}

/// Computes the nearest free desktop grid cell under `screen_px` (for single-item / Box drag-out).
#[must_use]
pub(crate) fn preview_target_cell(
    screen_px: (i32, i32),
    tile_rects_px: &[RectI32],
    exclude_idx: Option<usize>,
    grid: &DesktopGridSpec,
) -> Option<((usize, usize), RectI32, Rect)> {
    if grid.work_area_px.width <= 0 || grid.work_area_px.height <= 0 {
        return None;
    }
    let occupied = occupied_cells_from_rects(tile_rects_px, exclude_idx, grid);
    let (pc, pr) = grid.cursor_px_to_cell(screen_px.0, screen_px.1);
    let (c, r) = grid.nearest_free_cell(pc, pr, &occupied)?;
    let rect_px = grid.cell_rect(c, r);
    Some(((c, r), rect_px, rect_px_to_dip(rect_px, grid.dpi)))
}

/// Computes non-overlapping destination grid cells for all dragged icons preserving relative offsets.
#[must_use]
pub(crate) fn preview_multi_drop_cells(
    drop_screen_px: (i32, i32),
    items: &[DraggedUnboxedItem],
    tile_rects_px: &[RectI32],
    grid: &DesktopGridSpec,
) -> Vec<(usize, (usize, usize), RectI32, Rect)> {
    if items.is_empty() || grid.work_area_px.width <= 0 || grid.work_area_px.height <= 0 {
        return Vec::new();
    }
    let excluded: BTreeSet<usize> = items.iter().map(|it| it.entry_idx).collect();
    let mut occupied = occupied_cells_from_rects_excluding(tile_rects_px, &excluded, grid);
    let (ac, ar) = grid.cursor_px_to_cell(drop_screen_px.0, drop_screen_px.1);
    let max_c = grid.max_cols.saturating_sub(1) as isize;
    let max_r = grid.rows_per_col.saturating_sub(1) as isize;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let pref_c = (ac as isize + item.rel_col).clamp(0, max_c) as usize;
        let pref_r = (ar as isize + item.rel_row).clamp(0, max_r) as usize;
        if let Some((c, r)) = grid.nearest_free_cell(pref_c, pref_r, &occupied) {
            occupied.insert((c, r));
            let rect_px = grid.cell_rect(c, r);
            out.push((item.entry_idx, (c, r), rect_px, rect_px_to_dip(rect_px, grid.dpi)));
        }
    }
    out
}

/// Repositions all `items` to `drop_screen_px` preserving relative grid offsets without shifting unselected icons.
#[allow(clippy::too_many_arguments)]
pub(crate) fn reposition_unboxed_entries_at_drop(
    items: &[DraggedUnboxedItem],
    tile_rects_px: &mut [RectI32],
    tile_rects_dip: &mut [Rect],
    saved_positions: &mut BTreeMap<String, (i32, i32)>,
    drop_screen_px: (i32, i32),
    grid: &DesktopGridSpec,
) -> bool {
    let placed = preview_multi_drop_cells(drop_screen_px, items, tile_rects_px, grid);
    if placed.is_empty() {
        return false;
    }
    for (item, (_entry_idx, (col, row), rect_px, rect_dip)) in items.iter().zip(placed) {
        if let Some(slot) = tile_rects_px.get_mut(item.entry_idx) { *slot = rect_px; }
        if let Some(slot) = tile_rects_dip.get_mut(item.entry_idx) { *slot = rect_dip; }
        record_saved_position(saved_positions, &item.identity, grid.cell_screen_origin(col, row));
    }
    true
}

/// Moves ALL non-virtual dragged desktop items into `target_box`'s active manual tab in one batch.
pub(crate) fn add_unboxed_entries_to_box(
    items: &[DraggedUnboxedItem],
    entries: &[UnboxedDesktopEntry],
    target_box: BoxId,
    doc: &mut DesktopDocument,
    now_epoch_secs: u64,
) -> Vec<String> {
    let Some(tab_id) = doc.state().boxes.iter()
        .find(|b| b.id == target_box)
        .and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab))
        .filter(|t| matches!(t.source, TabSource::Manual))
        .map(|t| t.id)
    else { return Vec::new(); };
    let opts = ScanOptions { recursive: false, include_hidden: true, include_system: true };
    let mut moved_keys = Vec::new();
    for item in items {
        let Some(entry) = entries.get(item.entry_idx) else { continue; };
        if !entry.identity.is_virtual() && doc.add_item(tab_id, build_box_observation(entry, opts), now_epoch_secs).is_ok() {
            moved_keys.push(stable_identity_key(&entry.identity));
        }
    }
    moved_keys
}

fn build_box_observation(entry: &UnboxedDesktopEntry, opts: ScanOptions) -> ItemObservation {
    match WindowsFilesystem.inspect_entry(&entry.path, opts) {
        Ok(Some(scanned)) => {
            let mut o = scanned.to_observation();
            if let Ok(src) = WindowsIconProvider.resolve_source_key(&entry.path) {
                o.source = src;
            }
            o
        }
        _ => ItemObservation {
            source: entry.source.clone(),
            path: entry.path.to_string_lossy().into_owned(),
            display_name: entry.display_name.clone(),
            kind: if entry.path.is_dir() { ItemKind::Directory } else { ItemKind::File },
            metadata: ItemMetadata::default(),
        },
    }
}

/// Builds the active `UnboxedDragGhost` from either an internal desktop multi-drag or Box drag-out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_active_drag_ghost<'a>(
    drag: Option<&'a UnboxedDragState>,
    external: Option<&'a ExternalBoxDragPreview>,
    entries: &'a [UnboxedDesktopEntry],
    tile_rects_dip: &[Rect],
    bitmaps: &[Option<BitmapId>],
    external_icon: Option<BitmapId>,
) -> Option<UnboxedDragGhost<'a>> {
    if let Some(d) = drag
        && d.active
        && let Some(entry) = entries.get(d.anchor_idx)
    {
        let base = tile_rects_dip
            .get(d.anchor_idx)
            .copied()
            .unwrap_or_else(|| Rect::new(0.0, 0.0, 74.0, 96.0));
        return Some(UnboxedDragGhost {
            rect_dip: Rect::new(d.cur_x_dip - d.grab_offset_x, d.cur_y_dip - d.grab_offset_y, base.width, base.height),
            label: &entry.display_name,
            icon: bitmaps.get(d.anchor_idx).copied().flatten(),
            target_cells_dip: &d.target_cells_dip,
            item_count: d.items.len().max(1),
        });
    }
    external.map(|ext| UnboxedDragGhost {
        rect_dip: Rect::new(ext.cursor_local_dip.0 - 37.0, ext.cursor_local_dip.1 - 32.0, 74.0, 96.0),
        label: &ext.label,
        icon: external_icon,
        target_cells_dip: &ext.target_cells_dip,
        item_count: ext.item_count.max(1),
    })
}

#[cfg(test)]
#[path = "host_unboxed_drag_tests.rs"]
mod tests;
