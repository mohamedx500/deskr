//! Marquee tracking, multi-icon drag/drop completion, and returned-item placement for `HostUnboxedState`.
#![cfg(windows)]

use std::collections::BTreeMap;

use deskr_core::{
    BoxId, BoxPlacement, DesktopDocument, MonitorDescriptor, RectI32, ShellItemIdentity, dip_to_px,
    normalize_path_key,
};
use deskr_features::unboxed_grid::{
    allocate_non_overlapping_drop_cells, lookup_saved_position, record_saved_position,
    stable_identity_key,
};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;

use super::{HostUnboxedState, UnboxedInputResult};
use crate::host_unboxed_drag::{
    DraggedUnboxedItem, UNBOXED_DRAG_THRESHOLD_SQ, UnboxedDragState, add_unboxed_entries_to_box,
    apply_marquee_selection, occupied_cells_from_rects, preview_multi_drop_cells,
    reposition_unboxed_entries_at_drop, resolve_box_at_screen_px,
};

pub(super) struct OverlayInputEnv<'a> {
    pub(super) cached_placements: &'a BTreeMap<BoxId, BoxPlacement>,
    pub(super) monitors: &'a [MonitorDescriptor],
    pub(super) boxes_visible: bool,
}

impl HostUnboxedState {
    /// Assigns non-overlapping desktop slots for returned Box items and returns `(identity, screen_px)`.
    pub(crate) fn place_returned_items_with_coords(
        &mut self,
        identities: &[ShellItemIdentity],
        drop_screen_px: Option<(i32, i32)>,
        fallback_work_area: RectI32,
        fallback_dpi: u32,
    ) -> Vec<(ShellItemIdentity, (i32, i32))> {
        let grid = self.active_grid(fallback_work_area, fallback_dpi);
        let mut occupied = occupied_cells_from_rects(&self.tile_rects_px, None, &grid);
        let mut out = Vec::with_capacity(identities.len());
        for identity in identities {
            self.unsuppress_identity(identity);
        }
        if let Some(drop_px) = drop_screen_px {
            let slots = allocate_non_overlapping_drop_cells(
                identities.len(),
                drop_px,
                &mut occupied,
                &grid,
            );
            for (identity, (_, origin_px)) in identities.iter().zip(slots) {
                record_saved_position(&mut self.saved_positions, identity, origin_px);
                out.push((identity.clone(), origin_px));
            }
        } else {
            for identity in identities {
                let cell = self
                    .remembered_desktop_position(identity)
                    .and_then(|(rx, ry)| grid.captured_pos_to_cell(rx, ry))
                    .and_then(|(pc, pr)| grid.nearest_free_cell(pc, pr, &occupied))
                    .or_else(|| grid.first_free_cell(&occupied));
                if let Some((c, r)) = cell {
                    occupied.insert((c, r));
                    let origin_px = grid.cell_screen_origin(c, r);
                    record_saved_position(&mut self.saved_positions, identity, origin_px);
                    out.push((identity.clone(), origin_px));
                }
            }
        }
        if !out.is_empty() {
            self.positions_dirty.set(true);
            self.dirty = true;
        }
        out
    }

    /// Queues targeted native `IFolderView` positioning for explicitly returned/moved items.
    pub(crate) fn queue_native_positions(&mut self, targets: Vec<(ShellItemIdentity, (i32, i32))>) {
        self.pending_native_positions.extend(targets);
    }

    /// Takes queued targeted native `IFolderView` positions for flushing once Explorer is visible.
    pub(crate) fn take_pending_native_positions(&mut self) -> Vec<(ShellItemIdentity, (i32, i32))> {
        std::mem::take(&mut self.pending_native_positions)
    }

    /// Removes `keys` from the unboxed overlay selection (e.g., after dropping into a Box).
    pub(crate) fn remove_selected_keys(&mut self, keys: &[String]) {
        for k in keys {
            self.selected_keys.remove(k);
        }
        self.dirty = true;
    }

    /// Repositions dragged unboxed desktop items at `drop_screen_px`, returning `(identity, origin_px)`.
    pub(crate) fn reposition_dragged_items_at(
        &mut self,
        items: &[DraggedUnboxedItem],
        drop_screen_px: (i32, i32),
        manager: &WindowsDesktopManager,
    ) -> Vec<(ShellItemIdentity, (i32, i32))> {
        let grid = self.active_grid(self.work_area_px, self.dpi);
        if !reposition_unboxed_entries_at_drop(
            items,
            &mut self.tile_rects_px,
            &mut self.tile_rects_dip,
            &mut self.saved_positions,
            drop_screen_px,
            &grid,
        ) {
            return Vec::new();
        }
        if let Some(win) = manager.unboxed_overlay() {
            win.set_passthrough_hit_rects(
                self.tile_rects_px.is_empty(),
                self.tile_rects_px.clone(),
            );
        }
        self.positions_dirty.set(true);
        self.dirty = true;
        items
            .iter()
            .filter_map(|it| {
                lookup_saved_position(&self.saved_positions, &it.identity)
                    .map(|pos| (it.identity.clone(), pos))
            })
            .collect()
    }

    fn unsuppress_identity(&mut self, identity: &ShellItemIdentity) {
        self.suppressed_hidden_keys
            .remove(&stable_identity_key(identity));
        if !identity.is_virtual() {
            let norm = normalize_path_key(identity.resolvable_name());
            if !norm.is_empty() {
                self.suppressed_hidden_keys.remove(&format!("path:{norm}"));
            }
        }
    }

    fn remembered_desktop_position(&self, identity: &ShellItemIdentity) -> Option<(i32, i32)> {
        if let Some(pos) = lookup_saved_position(&self.saved_positions, identity) {
            return Some(pos);
        }
        let target_key = stable_identity_key(identity);
        let target_fid = identity.primary_file_id();
        let target_path = normalize_path_key(identity.resolvable_name());
        self.cached_shell_items
            .iter()
            .find(|si| {
                stable_identity_key(&si.identity) == target_key
                    || (target_fid.is_some() && si.identity.primary_file_id() == target_fid)
                    || (!target_path.is_empty()
                        && normalize_path_key(si.identity.resolvable_name()) == target_path)
            })
            .and_then(|si| si.original_pos_px)
    }

    pub(super) fn on_pointer_moved(
        &mut self,
        x_dip: f32,
        y_dip: f32,
        screen_px: Option<(i32, i32)>,
        doc: &DesktopDocument,
        env: &OverlayInputEnv<'_>,
    ) -> UnboxedInputResult {
        if self.marquee.is_some() {
            self.step_marquee_move(x_dip, y_dip);
            return UnboxedInputResult::default();
        }
        if self.drag.is_some() {
            return self.step_drag_move(x_dip, y_dip, screen_px, doc, env);
        }
        let hit = self.hit_test_dip(x_dip, y_dip);
        if self.hovered_idx != hit {
            self.hovered_idx = hit;
            self.dirty = true;
        }
        UnboxedInputResult::default()
    }

    fn step_marquee_move(&mut self, x_dip: f32, y_dip: f32) {
        if let Some(ref mut m) = self.marquee {
            m.cur_x_dip = x_dip;
            m.cur_y_dip = y_dip;
            if !m.active {
                let (dx, dy) = (x_dip - m.start_x_dip, y_dip - m.start_y_dip);
                m.active = dx * dx + dy * dy >= UNBOXED_DRAG_THRESHOLD_SQ;
            }
            if m.active {
                self.selected_keys = apply_marquee_selection(
                    m.rect_dip(),
                    &self.entries,
                    &self.tile_rects_dip,
                    &m.base_selected_keys,
                    m.ctrl_held,
                    m.shift_held,
                );
                self.dirty = true;
            }
        }
    }

    fn step_drag_move(
        &mut self,
        x_dip: f32,
        y_dip: f32,
        screen_px: Option<(i32, i32)>,
        doc: &DesktopDocument,
        env: &OverlayInputEnv<'_>,
    ) -> UnboxedInputResult {
        let fallback_pt = self.dip_to_screen_px(x_dip, y_dip);
        let grid = self.active_grid(self.work_area_px, self.dpi);
        let mut crossed_now = false;
        if let Some(ref mut d) = self.drag {
            d.cur_x_dip = x_dip;
            d.cur_y_dip = y_dip;
            if screen_px.is_some() {
                d.screen_px = screen_px;
            }
            if !d.active {
                let (dx, dy) = (x_dip - d.start_x_dip, y_dip - d.start_y_dip);
                if dx * dx + dy * dy >= UNBOXED_DRAG_THRESHOLD_SQ {
                    d.active = true;
                    crossed_now = true;
                }
            }
        }
        if crossed_now
            && !crate::host_adapter::is_headless_test_desktop()
            && let Some(ole_payload) = self.take_ole_drag_if_files()
        {
            self.dirty = true;
            return UnboxedInputResult {
                start_ole_drag: Some(ole_payload),
                ..Default::default()
            };
        }
        if let Some(ref mut d) = self.drag
            && d.active
        {
            let pt = d.screen_px.unwrap_or(fallback_pt);
            let over_box = resolve_box_at_screen_px(
                pt,
                doc,
                env.cached_placements,
                env.monitors,
                env.boxes_visible,
            )
            .is_some();
            d.target_cells_dip = if over_box {
                Vec::new()
            } else {
                preview_multi_drop_cells(pt, &d.items, &self.tile_rects_px, &grid)
                    .into_iter()
                    .map(|(_, _, _, r)| r)
                    .collect()
            };
            self.dirty = true;
        }
        UnboxedInputResult::default()
    }

    fn take_ole_drag_if_files(
        &mut self,
    ) -> Option<(Vec<DraggedUnboxedItem>, Vec<std::path::PathBuf>)> {
        let drag = self.drag.as_ref()?;
        let paths: Vec<std::path::PathBuf> = drag
            .items
            .iter()
            .filter_map(|it| self.entries.get(it.entry_idx))
            .filter(|e| !e.identity.is_virtual())
            .map(|e| e.path.clone())
            .collect();
        if paths.is_empty() {
            return None;
        }
        let taken = self.drag.take()?;
        Some((taken.items, paths))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn on_left_mouse_up(
        &mut self,
        x_dip: f32,
        y_dip: f32,
        screen_px: Option<(i32, i32)>,
        doc: &mut DesktopDocument,
        env: &OverlayInputEnv<'_>,
        manager: &WindowsDesktopManager,
        now_epoch_secs: u64,
    ) -> UnboxedInputResult {
        if let Some(m) = self.marquee.take() {
            if m.active {
                self.dirty = true;
            }
            return UnboxedInputResult::default();
        }
        let Some(d) = self.drag.take() else {
            return UnboxedInputResult::default();
        };
        if !d.active {
            if d.collapse_on_click_up
                && let Some(entry) = self.entries.get(d.anchor_idx)
            {
                let key = stable_identity_key(&entry.identity);
                self.selected_keys.clear();
                self.selected_keys.insert(key);
                self.dirty = true;
            }
            return UnboxedInputResult::default();
        }
        self.dirty = true;
        if screen_px.is_none() && x_dip == 0.0 && y_dip == 0.0 {
            return UnboxedInputResult::default();
        }
        let drop_px = screen_px
            .or(d.screen_px)
            .unwrap_or_else(|| self.dip_to_screen_px(x_dip, y_dip));
        self.finish_active_drag_drop(d, drop_px, doc, env, manager, now_epoch_secs)
    }

    fn finish_active_drag_drop(
        &mut self,
        d: UnboxedDragState,
        drop_px: (i32, i32),
        doc: &mut DesktopDocument,
        env: &OverlayInputEnv<'_>,
        manager: &WindowsDesktopManager,
        now_epoch_secs: u64,
    ) -> UnboxedInputResult {
        if let Some(target_box) = resolve_box_at_screen_px(
            drop_px,
            doc,
            env.cached_placements,
            env.monitors,
            env.boxes_visible,
        ) {
            let moved = add_unboxed_entries_to_box(
                &d.items,
                &self.entries,
                target_box,
                doc,
                now_epoch_secs,
            );
            if !moved.is_empty() {
                for k in &moved {
                    self.selected_keys.remove(k);
                }
                return UnboxedInputResult {
                    doc_changed: true,
                    ..Default::default()
                };
            }
        }
        let grid = self.active_grid(self.work_area_px, self.dpi);
        if reposition_unboxed_entries_at_drop(
            &d.items,
            &mut self.tile_rects_px,
            &mut self.tile_rects_dip,
            &mut self.saved_positions,
            drop_px,
            &grid,
        ) {
            if let Some(win) = manager.unboxed_overlay() {
                win.set_passthrough_hit_rects(
                    self.tile_rects_px.is_empty(),
                    self.tile_rects_px.clone(),
                );
            }
            self.positions_dirty.set(true);
            return UnboxedInputResult {
                positions_changed: true,
                ..Default::default()
            };
        }
        UnboxedInputResult::default()
    }

    fn dip_to_screen_px(&self, x_dip: f32, y_dip: f32) -> (i32, i32) {
        (
            self.work_area_px.x + dip_to_px(x_dip, self.dpi),
            self.work_area_px.y + dip_to_px(y_dip, self.dpi),
        )
    }
}
