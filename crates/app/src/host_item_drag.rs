//! Native Shell OLE outbound Box item drag, inter-Box/Tab moves, and "Return to Desktop" ops.
#![cfg(windows)]

use std::path::PathBuf;

use deskr_core::{
    BoxId, FileObjectId, ItemId, ItemKind, ItemRef, MonitorDescriptor, RectI32, ShellItemIdentity,
    TabId, TabSource,
};
use deskr_platform_windows::shell_desktop_view::position_native_desktop_items;

use crate::host_dnd::ActiveInternalDrag;
use crate::host_dnd::desktop::compute_native_drop_positions;
use crate::host_input::HostInputContext;
use crate::host_unboxed::HostUnboxedState;

/// Legacy placeholder kept for compatibility with hold-open checks (OLE drags are modal).
#[derive(Debug, Clone)]
pub(crate) struct ActiveBoxItemDrag {
    pub(crate) source_box: BoxId,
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

/// Starts a genuine Windows Shell OLE `DoDragDrop` for ALL selected items in `box_id`
/// (Manual, FolderPortal, or RuleBased) so drags float ABOVE open apps and drop natively into
/// IDEs, browsers, File Explorer, other Boxes/Tabs, or onto the Desktop.
pub(crate) fn begin_box_item_drag(
    box_id: BoxId,
    items: Vec<ItemId>,
    hctx: &mut HostInputContext<'_>,
) {
    let Some((tab_id, is_manual)) = hctx
        .doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == box_id)
        .and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab))
        .map(|t| (t.id, matches!(t.source, TabSource::Manual)))
    else {
        return;
    };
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
    if paths.is_empty() {
        return;
    }
    let internal = ActiveInternalDrag::BoxItems {
        source_box: box_id,
        source_tab: tab_id,
        source_is_manual: is_manual,
        item_ids: items.clone(),
        paths,
    };
    let outcome = hctx.dnd.start_outbound_drag_detailed(internal);
    hctx.render.mark_box_dirty(box_id);
    if let Some(out) = outcome
        && !out.consumed_by_deskr_target
        && is_manual
        && !out.result.escaped
        && out.result.ended_over_native_desktop
    {
        return_items_to_desktop(box_id, tab_id, &items, out.result.end_screen_px, hctx);
    }
}

/// No-op hook retained for box pointer move dispatch (all item drags run natively via OLE `DoDragDrop`).
pub(crate) fn step_box_item_drag(
    _box_id: BoxId,
    _x_dip: f32,
    _y_dip: f32,
    _screen_px: Option<(i32, i32)>,
    hctx: &mut HostInputContext<'_>,
) -> bool {
    hctx.render.active_item_drag.is_some()
}

/// Completes any synthetic active drag on mouse release (no-op for native OLE drags).
pub(crate) fn finish_box_item_drag(
    _box_id: BoxId,
    _x_dip: f32,
    _y_dip: f32,
    _screen_px: Option<(i32, i32)>,
    hctx: &mut HostInputContext<'_>,
) -> bool {
    hctx.render.active_item_drag.take().is_some()
}

/// Cancels any active Box item drag state cleanly (e.g. on focus loss).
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

/// Removes manual-tab items from a Box and places ONLY those exact items onto the Desktop in
/// clean non-overlapping grid slots without disturbing any existing unmanaged desktop icons.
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
    let placed =
        hctx.unboxed
            .place_returned_items_with_coords(&identities, drop_screen_px, wa, dpi);
    if let Some(drop_px) = drop_screen_px
        && !crate::host_adapter::is_headless_test_desktop()
    {
        if hctx.unboxed.is_active() {
            hctx.unboxed.queue_native_positions(placed);
        } else {
            let targets = compute_native_drop_positions(&identities, drop_px, hctx.monitors);
            let _ = position_native_desktop_items(&targets, hctx.monitors);
        }
    }
    hctx.persistence.mark_dirty(hctx.now_mono);
    *hctx.layout_dirty = true;
    hctx.render.workspace_changed = true;
    hctx.render.mark_box_dirty(box_id);
    hctx.unboxed.mark_dirty();
    true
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

#[cfg(test)]
#[path = "host_item_drag_tests.rs"]
mod tests;
