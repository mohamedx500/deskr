//! Capture-driven Box-to-Desktop drag-out, inter-Box item moves, and "Return to Desktop" ops.
#![cfg(windows)]

use std::path::PathBuf;

use deskr_core::{
    BoxId, FileObjectId, IconSourceKey, ItemId, ItemKind, ItemRef, MonitorDescriptor, RectI32,
    ShellItemIdentity, TabId, TabSource, dip_to_px, placement_to_screen_px, px_to_dip,
};
use deskr_platform::ShellFileOps;
use deskr_platform_windows::shell_ops::WindowsShellOps;
use deskr_ui_kit::BoxHitTarget;

use crate::host_input::HostInputContext;
use crate::host_unboxed::HostUnboxedState;
use crate::host_unboxed_drag::{
    ExternalBoxDragPreview, preview_target_cell, resolve_box_at_screen_px,
};

/// Active left-button item drag captured directly by a Manual-tab Box window.
#[derive(Debug, Clone)]
pub(crate) struct ActiveBoxItemDrag {
    pub(crate) source_box: BoxId,
    pub(crate) source_tab: TabId,
    pub(crate) items: Vec<ItemId>,
    pub(crate) label: String,
    pub(crate) source: IconSourceKey,
    pub(crate) path: PathBuf,
    pub(crate) content_stamp: Option<(u64, u64)>,
    pub(crate) hovered_box: Option<BoxId>,
}

/// Converts a boxed [`ItemRef`] into a matching persistent [`ShellItemIdentity`].
#[must_use]
pub(crate) fn item_ref_to_shell_identity(item: &ItemRef) -> ShellItemIdentity {
    let fid = FileObjectId::from_icon_source(&item.source);
    if item.path.to_ascii_lowercase().ends_with(".lnk") {
        ShellItemIdentity::Shortcut {
            link_file_id: fid,
            link_path: item.path.clone(),
            target_file_id: None,
            target_path: None,
            arguments_hash_hex: None,
        }
    } else {
        ShellItemIdentity::filesystem(fid, &item.path, item.kind == ItemKind::Directory)
    }
}

/// Starts a capture-driven drag for Manual tabs (enabling Box-to-Desktop drag-out) or OLE drag for portals.
pub(crate) fn begin_box_item_drag(
    box_id: BoxId,
    items: Vec<ItemId>,
    hctx: &mut HostInputContext<'_>,
) {
    let Some(tab) = hctx
        .doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == box_id)
        .and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab))
    else {
        return;
    };
    let tab_id = tab.id;
    if !matches!(tab.source, TabSource::Manual) {
        let paths: Vec<PathBuf> = items
            .iter()
            .filter_map(|id| {
                hctx.doc
                    .state()
                    .items
                    .get(id)
                    .map(|i| PathBuf::from(&i.path))
            })
            .collect();
        let _ = hctx.dnd.start_outbound_drag(box_id, tab_id, items, paths);
        hctx.render.mark_box_dirty(box_id);
        return;
    }
    let Some(first) = items
        .iter()
        .find_map(|id| hctx.doc.state().items.get(id))
        .cloned()
    else {
        return;
    };
    let label = if items.len() > 1 {
        format!("{} (+{})", first.display_name, items.len() - 1)
    } else {
        first.display_name.clone()
    };
    hctx.render.active_item_drag = Some(ActiveBoxItemDrag {
        source_box: box_id,
        source_tab: tab_id,
        items,
        label,
        source: first.source,
        path: PathBuf::from(&first.path),
        content_stamp: Some((
            first.metadata.size_bytes,
            first.metadata.modified_epoch_secs,
        )),
        hovered_box: None,
    });
    hctx.render.mark_box_dirty(box_id);
}

/// Updates floating desktop preview or target-Box highlight while dragging an item out of a Box.
pub(crate) fn step_box_item_drag(
    box_id: BoxId,
    x_dip: f32,
    y_dip: f32,
    screen_px: Option<(i32, i32)>,
    hctx: &mut HostInputContext<'_>,
) -> bool {
    if hctx.render.active_item_drag.is_none() {
        return false;
    }
    let pt = screen_px.unwrap_or_else(|| box_dip_to_screen_px(box_id, x_dip, y_dip, hctx));
    let target_box = resolve_box_at_screen_px(
        pt,
        hctx.doc,
        hctx.cached_placements,
        hctx.monitors,
        *hctx.boxes_visible,
    );
    let next_hover = target_box.filter(|&id| id != box_id);
    let (prev_hover, preview) = {
        let Some(ref mut drag) = hctx.render.active_item_drag else {
            return false;
        };
        let prev = std::mem::replace(&mut drag.hovered_box, next_hover);
        let preview = target_box
            .is_none()
            .then(|| build_external_drag_preview(drag, pt, hctx.unboxed, hctx.monitors));
        (prev, preview)
    };
    if prev_hover != next_hover {
        hctx.dnd.shared.borrow_mut().active_hover_box = next_hover;
        if let Some(p) = prev_hover {
            hctx.render.mark_box_dirty(p);
        }
        if let Some(n) = next_hover {
            hctx.render.mark_box_dirty(n);
        }
    }
    hctx.unboxed.set_external_drag_preview(preview);
    true
}

fn build_external_drag_preview(
    drag: &ActiveBoxItemDrag,
    pt: (i32, i32),
    unboxed: &HostUnboxedState,
    monitors: &[MonitorDescriptor],
) -> ExternalBoxDragPreview {
    let (wa, dpi) = overlay_work_area_and_dpi(unboxed, monitors);
    let grid = unboxed.active_grid(wa, dpi);
    let target_cells_dip: Vec<_> = preview_target_cell(pt, unboxed.tile_rects_px(), None, &grid)
        .map(|(_, _, r)| r)
        .into_iter()
        .collect();
    ExternalBoxDragPreview {
        label: drag.label.clone(),
        source: drag.source.clone(),
        path: drag.path.clone(),
        content_stamp: drag.content_stamp,
        cursor_local_dip: (px_to_dip(pt.0 - wa.x, dpi), px_to_dip(pt.1 - wa.y, dpi)),
        target_cells_dip,
        item_count: drag.items.len(),
    }
}

/// Completes a Box item drag on release: reorders in same Box, moves to target Box, or returns to Desktop.
pub(crate) fn finish_box_item_drag(
    box_id: BoxId,
    x_dip: f32,
    y_dip: f32,
    screen_px: Option<(i32, i32)>,
    hctx: &mut HostInputContext<'_>,
) -> bool {
    let Some(drag) = hctx.render.active_item_drag.take() else {
        return false;
    };
    hctx.unboxed.set_external_drag_preview(None);
    hctx.dnd.shared.borrow_mut().active_hover_box = None;
    if let Some(prev) = drag.hovered_box {
        hctx.render.mark_box_dirty(prev);
    }
    if screen_px.is_none() && x_dip == 0.0 && y_dip == 0.0 {
        hctx.render.mark_box_dirty(drag.source_box);
        return true;
    }
    let drop_px = screen_px.unwrap_or_else(|| box_dip_to_screen_px(box_id, x_dip, y_dip, hctx));
    match resolve_box_at_screen_px(
        drop_px,
        hctx.doc,
        hctx.cached_placements,
        hctx.monitors,
        *hctx.boxes_visible,
    ) {
        Some(target) if target == drag.source_box => {
            if let Some(hm) = hctx.render.hit_maps.get(&box_id)
                && let BoxHitTarget::ItemTile { slot_idx, .. } = hm.hit_test(x_dip, y_dip)
                && hctx
                    .doc
                    .reorder_tab_items(drag.source_tab, &drag.items, slot_idx)
                    .is_ok()
            {
                hctx.persistence.mark_dirty(hctx.now_mono);
                hctx.render.mark_box_dirty(box_id);
            }
        }
        Some(target) => move_items_to_target_box(&drag, target, hctx),
        None => {
            return_items_to_desktop(
                drag.source_box,
                drag.source_tab,
                &drag.items,
                Some(drop_px),
                hctx,
            );
        }
    }
    true
}

/// Cancels any active Box item drag cleanly (e.g. on focus loss).
pub(crate) fn cancel_active_item_drag(hctx: &mut HostInputContext<'_>) {
    if let Some(drag) = hctx.render.active_item_drag.take() {
        hctx.unboxed.set_external_drag_preview(None);
        hctx.dnd.shared.borrow_mut().active_hover_box = None;
        hctx.render.mark_box_dirty(drag.source_box);
        if let Some(prev) = drag.hovered_box {
            hctx.render.mark_box_dirty(prev);
        }
    }
}

/// Removes manual-tab items from a Box and places them back onto `UnboxedDesktopOverlay`.
pub(crate) fn return_items_to_desktop(
    box_id: BoxId,
    tab_id: TabId,
    items: &[ItemId],
    drop_screen_px: Option<(i32, i32)>,
    hctx: &mut HostInputContext<'_>,
) -> bool {
    let mut identities = Vec::with_capacity(items.len());
    let mut removed_any = false;
    for &id in items {
        let ident = hctx
            .doc
            .state()
            .items
            .get(&id)
            .map(item_ref_to_shell_identity);
        if matches!(hctx.doc.remove_item_from_manual_tab(tab_id, id), Ok(true)) {
            removed_any = true;
            if let Some(sh) = ident {
                identities.push(sh);
            }
        }
    }
    if !removed_any {
        return false;
    }
    let inter = hctx.render.interactions.entry(box_id).or_default();
    for &id in items {
        inter.selected.remove(&id);
    }
    let (wa, dpi) = overlay_work_area_and_dpi(hctx.unboxed, hctx.monitors);
    hctx.unboxed
        .place_returned_items(&identities, drop_screen_px, wa, dpi);
    hctx.persistence.mark_dirty(hctx.now_mono);
    *hctx.layout_dirty = true;
    hctx.render.workspace_changed = true;
    hctx.render.mark_all_dirty();
    hctx.unboxed.mark_dirty();
    true
}

fn move_items_to_target_box(
    drag: &ActiveBoxItemDrag,
    target_box: BoxId,
    hctx: &mut HostInputContext<'_>,
) {
    let Some((target_tab, target_source)) = hctx
        .doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == target_box)
        .and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab))
        .map(|t| (t.id, t.source.clone()))
    else {
        return;
    };
    match target_source {
        TabSource::Manual => {
            let mut moved = false;
            for &id in &drag.items {
                if hctx.doc.move_item(id, drag.source_tab, target_tab).is_ok() {
                    moved = true;
                }
            }
            if moved {
                let inter = hctx.render.interactions.entry(drag.source_box).or_default();
                for &id in &drag.items {
                    inter.selected.remove(&id);
                }
                hctx.persistence.mark_dirty(hctx.now_mono);
                *hctx.layout_dirty = true;
                hctx.render.mark_all_dirty();
            }
        }
        TabSource::FolderPortal { root_path, .. } => {
            let paths: Vec<PathBuf> = drag
                .items
                .iter()
                .filter_map(|id| {
                    hctx.doc
                        .state()
                        .items
                        .get(id)
                        .map(|i| PathBuf::from(&i.path))
                })
                .collect();
            if !paths.is_empty() {
                let _ = WindowsShellOps.copy_items(&paths, &PathBuf::from(root_path));
            }
        }
        TabSource::RuleBased { .. } => {}
    }
}

fn overlay_work_area_and_dpi(
    unboxed: &HostUnboxedState,
    monitors: &[MonitorDescriptor],
) -> (RectI32, u32) {
    let (wa, dpi) = unboxed.work_area_and_dpi();
    if wa.width > 0 && wa.height > 0 {
        return (wa, dpi.max(96));
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .map_or((RectI32::new(0, 0, 1920, 1032), 96), |m| {
            (m.work_area_px, m.dpi.max(96))
        })
}

fn box_dip_to_screen_px(
    box_id: BoxId,
    x_dip: f32,
    y_dip: f32,
    hctx: &HostInputContext<'_>,
) -> (i32, i32) {
    let fallback = hctx
        .monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| hctx.monitors.first());
    if let Some(pl) = hctx
        .cached_placements
        .get(&box_id)
        .or_else(|| hctx.doc.state().default_layouts.get(&box_id))
        && let Some(mon) = hctx
            .monitors
            .iter()
            .find(|m| m.stable_id == pl.monitor_id)
            .or(fallback)
    {
        let (bx, by, _, _) = placement_to_screen_px(pl, mon);
        let dpi = mon.dpi.max(96);
        return (bx + dip_to_px(x_dip, dpi), by + dip_to_px(y_dip, dpi));
    }
    (x_dip.round() as i32, y_dip.round() as i32)
}

#[cfg(test)]
#[path = "host_item_drag_tests.rs"]
mod tests;
