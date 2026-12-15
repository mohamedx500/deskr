//! Executes high-level box interaction actions (launch, drag, move/resize, rename, delete, rollup, tab switch).
#![cfg(windows)]

#[path = "host_box_tabs.rs"]
mod box_tabs;
#[path = "host_input_geometry.rs"]
mod geometry;

pub(crate) use box_tabs::{
    begin_tab_rename, box_holds_open, commit_pending_tab_rename, commit_tab_rename,
    ensure_dedup_on_desktop_drop, is_cursor_far_from_box, quick_add_tab,
    reconcile_pending_auto_rollups, sync_all_box_hold_open, workspace_has_desktop_items,
};
pub(crate) use geometry::{
    active_topology_key, build_drag_context, cursor_monitor_dip, resolved_box_placement,
};

use std::path::PathBuf;

use deskr_core::{BoxId, ItemId, RectDip, TabSource, dip_to_px};
use deskr_features::box_interaction::BoxInteractionAction;
use deskr_platform::{ShellExecutor, ShellFileOps};
use deskr_platform_windows::shell_ops::WindowsShellOps;

use crate::host_input::HostInputContext;
use crate::host_menus::handle_box_context_menu;
use geometry::apply_move_or_resize_box;

pub(crate) fn apply_box_action(
    box_id: BoxId,
    action: BoxInteractionAction,
    hctx: &mut HostInputContext<'_>,
) {
    match action {
        BoxInteractionAction::None => {}
        BoxInteractionAction::Redraw => hctx.render.mark_box_dirty(box_id),
        BoxInteractionAction::ToggleRollup(id) => toggle_rollup(id, hctx),
        BoxInteractionAction::SwitchTab(id, tab_id) => switch_tab(id, tab_id, hctx),
        BoxInteractionAction::AddTab(id) => quick_add_tab(id, hctx),
        BoxInteractionAction::BeginTabRename(id, tab_id) => begin_tab_rename(id, tab_id, hctx),
        BoxInteractionAction::CommitTabRename { tab_id, new_name } => {
            commit_tab_rename(box_id, tab_id, new_name, hctx);
        }
        BoxInteractionAction::OpenBoxMenu {
            box_id, anchor_dip, ..
        } => {
            if let Some(win) = hctx.manager.get(box_id)
                && let Ok((l, t, r, _b)) = win.bounds()
            {
                let dpi = win.current_dpi().max(96);
                let (sx, sy) = anchor_dip.map_or(((l + r) / 2, t + 28), |(ax, ay)| {
                    (l + dip_to_px(ax, dpi), t + dip_to_px(ay + 14.0, dpi))
                });
                handle_box_context_menu(box_id, 16.0, 16.0, sx, sy, hctx);
            }
        }
        BoxInteractionAction::LaunchItems(ids) => launch_items(&ids, hctx),
        BoxInteractionAction::StartOutboundDrag { box_id, items } => {
            start_outbound_drag(box_id, items, hctx);
        }
        BoxInteractionAction::MoveBox { box_id, new_origin } => {
            apply_move_or_resize_box(box_id, Some(new_origin), None, false, hctx);
        }
        BoxInteractionAction::ResizeBox { box_id, new_rect } => {
            apply_move_or_resize_box(box_id, None, Some(new_rect), false, hctx);
        }
        BoxInteractionAction::FinishBoxDrag {
            box_id,
            final_rect,
            is_move,
        } => {
            let origin = is_move.then_some((final_rect.x, final_rect.y));
            let rect = (!is_move).then_some(final_rect);
            apply_move_or_resize_box(box_id, origin, rect, true, hctx);
        }
        BoxInteractionAction::CommitRename { item_id, new_name } => {
            commit_rename(box_id, item_id, new_name, hctx);
        }
        BoxInteractionAction::DeleteItems { box_id, items } => {
            delete_box_items(box_id, &items, hctx);
        }
    }
}

fn toggle_rollup(id: BoxId, hctx: &mut HostInputContext<'_>) {
    let auto_on = hctx
        .doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == id)
        .is_some_and(|b| b.auto_rollup);
    if auto_on {
        hctx.render.anim.toggle_auto_rollup_now(
            id,
            hctx.motion,
            hctx.render.visual_prefs.reduce_animations,
        );
        hctx.render.mark_box_dirty(id);
        return;
    }
    let topo = active_topology_key(hctx.doc.state(), hctx.monitors);
    let cur = resolved_box_placement(hctx.doc, hctx.monitors, id).is_some_and(|p| p.rolled_up);
    if hctx.doc.set_box_rolled_up(topo.as_ref(), id, !cur).is_ok() {
        hctx.persistence.mark_dirty(hctx.now_mono);
        *hctx.layout_dirty = true;
        hctx.render.workspace_changed = true;
        hctx.render.mark_box_dirty(id);
    }
}

pub(crate) fn handle_wheel_box(box_id: BoxId, delta_y: f32, hctx: &mut HostInputContext<'_>) {
    let max_scroll = hctx
        .render
        .hit_maps
        .get(&box_id)
        .map_or(0.0, deskr_ui_kit::BoxHitMap::max_scroll_dip);
    let act = hctx
        .render
        .interactions
        .entry(box_id)
        .or_default()
        .on_wheel(delta_y, max_scroll);
    apply_box_action(box_id, act, hctx);
}

pub(crate) fn reveal_focused_item_in_scroll(
    box_id: BoxId,
    ordered: &[ItemId],
    hctx: &mut HostInputContext<'_>,
) {
    let Some(hm) = hctx.render.hit_maps.get(&box_id) else {
        return;
    };
    let c = hm.content_rect();
    let content_dip = RectDip::new(c.x, c.y, c.width, c.height);
    let Some(view) = hctx
        .doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == box_id)
        .and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab))
        .map(|t| t.view)
    else {
        return;
    };
    let inter = hctx.render.interactions.entry(box_id).or_default();
    if let Some(foc) = inter.focused
        && let Some(idx) = ordered.iter().position(|&id| id == foc)
    {
        inter.scroll_offset_dip = deskr_core::scroll_offset_to_reveal_index(
            content_dip,
            idx,
            ordered.len(),
            &view,
            inter.scroll_offset_dip,
        );
    }
}

fn switch_tab(id: BoxId, tab_id: deskr_core::TabId, hctx: &mut HostInputContext<'_>) {
    if hctx.doc.set_active_tab(id, tab_id).is_ok() {
        hctx.render.anim.on_tab_switched(
            id,
            hctx.motion,
            hctx.render.visual_prefs.reduce_animations,
        );
        hctx.persistence.mark_dirty(hctx.now_mono);
        hctx.render.workspace_changed = true;
        hctx.render.mark_box_dirty(id);
    }
}

fn launch_items(ids: &[ItemId], hctx: &mut HostInputContext<'_>) {
    for &id in ids {
        if let Some(item) = hctx.doc.state().items.get(&id).cloned()
            && WindowsShellOps
                .open_item(&PathBuf::from(&item.path))
                .is_ok()
        {
            hctx.doc.record_item_launch(id);
            hctx.persistence.mark_dirty(hctx.now_mono);
        }
    }
}

fn start_outbound_drag(box_id: BoxId, items: Vec<ItemId>, hctx: &mut HostInputContext<'_>) {
    crate::host_item_drag::begin_box_item_drag(box_id, items, hctx);
}

fn commit_rename(
    box_id: BoxId,
    item_id: ItemId,
    new_name: String,
    hctx: &mut HostInputContext<'_>,
) {
    if let Some(old_path) = hctx
        .doc
        .state()
        .items
        .get(&item_id)
        .map(|i| PathBuf::from(&i.path))
        && let Ok(new_path) = WindowsShellOps.rename_item(&old_path, &new_name)
        && hctx
            .doc
            .rename_item_in_doc(item_id, new_path.to_string_lossy().into_owned(), new_name)
            .is_ok()
    {
        hctx.persistence.mark_dirty(hctx.now_mono);
        hctx.render.mark_box_dirty(box_id);
    }
}

fn delete_box_items(box_id: BoxId, items: &[ItemId], hctx: &mut HostInputContext<'_>) {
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
    if matches!(tab.source, TabSource::Manual) {
        crate::host_item_drag::return_items_to_desktop(box_id, tab_id, items, None, hctx);
    } else {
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
        let _ = WindowsShellOps.recycle_items(&paths);
    }
}

#[cfg(test)]
#[path = "host_input_tests.rs"]
mod tests;
