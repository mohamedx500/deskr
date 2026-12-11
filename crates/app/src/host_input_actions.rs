//! Executes high-level box interaction actions (launch, drag, move/resize, rename, delete, rollup, tab switch).
#![cfg(windows)]

#[path = "host_box_tabs.rs"]
mod box_tabs;
pub(crate) use box_tabs::{
    begin_tab_rename, box_holds_open, commit_pending_tab_rename, commit_tab_rename,
    ensure_dedup_on_desktop_drop, is_cursor_far_from_box, quick_add_tab,
    reconcile_pending_auto_rollups, sync_all_box_hold_open,
};

use std::path::PathBuf;

use deskr_core::{
    BoxId, BoxPlacement, DesktopDocument, ItemId, MonitorDescriptor, MonitorTopologyKey, RectDip,
    SnapConfig, TabSource, WorkspaceState, dip_to_px, move_box, move_box_live, px_to_dip,
    resize_box, resize_box_live,
};
use deskr_features::box_interaction::{BoxDragContext, BoxInteractionAction};
use deskr_platform::{ShellExecutor, ShellFileOps};
use deskr_platform_windows::shell_ops::WindowsShellOps;
use deskr_ui_kit::{LayoutDirection, Point};

use crate::host_input::HostInputContext;
use crate::host_menus::handle_box_context_menu;

pub(crate) fn active_topology_key(
    state: &WorkspaceState,
    monitors: &[MonitorDescriptor],
) -> Option<MonitorTopologyKey> {
    if monitors.is_empty() {
        return None;
    }
    let key = MonitorTopologyKey::from_monitors(monitors);
    state.topology_layouts.contains_key(&key).then_some(key)
}

pub(crate) fn resolved_box_placement<'a>(
    doc: &'a DesktopDocument,
    monitors: &[MonitorDescriptor],
    box_id: BoxId,
) -> Option<&'a BoxPlacement> {
    let state = doc.state();
    if let Some(key) = active_topology_key(state, monitors)
        && let Some(pl) = state
            .topology_layouts
            .get(&key)
            .and_then(|m| m.get(&box_id))
    {
        return Some(pl);
    }
    state.default_layouts.get(&box_id)
}

pub(crate) fn cursor_monitor_dip(
    hctx: &HostInputContext<'_>,
    box_id: BoxId,
    x_dip: f32,
    y_dip: f32,
    screen_px: Option<(i32, i32)>,
) -> Point {
    let pl = resolved_box_placement(hctx.doc, hctx.monitors, box_id);
    let mon = pl
        .and_then(|p| hctx.monitors.iter().find(|m| m.stable_id == p.monitor_id))
        .or_else(|| hctx.monitors.iter().find(|m| m.is_primary))
        .or_else(|| hctx.monitors.first());
    let origin_x = mon.map_or(0, |m| m.work_area_px.x);
    let origin_y = mon.map_or(0, |m| m.work_area_px.y);
    let dpi = hctx
        .manager
        .get(box_id)
        .map(|w| w.current_dpi().max(96))
        .or_else(|| mon.map(|m| m.dpi.max(96)))
        .unwrap_or(96);
    if let Some((sx, sy)) = screen_px {
        return Point::new(px_to_dip(sx - origin_x, dpi), px_to_dip(sy - origin_y, dpi));
    }
    if let Some(win) = hctx.manager.get(box_id)
        && let Ok((left_px, top_px, _, _)) = win.bounds()
    {
        return Point::new(
            px_to_dip(left_px - origin_x, dpi) + x_dip,
            px_to_dip(top_px - origin_y, dpi) + y_dip,
        );
    }
    pl.map_or_else(
        || Point::new(x_dip, y_dip),
        |p| Point::new(p.rect_dip.x + x_dip, p.rect_dip.y + y_dip),
    )
}

pub(crate) fn build_drag_context(
    hctx: &HostInputContext<'_>,
    box_id: BoxId,
    x_dip: f32,
    y_dip: f32,
    screen_px: Option<(i32, i32)>,
) -> Option<BoxDragContext> {
    let pl = resolved_box_placement(hctx.doc, hctx.monitors, box_id)?;
    Some(BoxDragContext {
        rect_dip: pl.rect_dip,
        cursor_mon_dip: cursor_monitor_dip(hctx, box_id, x_dip, y_dip, screen_px),
        frozen: pl.frozen,
        rolled_up: pl.rolled_up,
        rtl: hctx.render.catalog.direction() == LayoutDirection::Rtl,
        min_width_dip: SnapConfig::default().min_width_dip,
        min_height_dip: SnapConfig::default().min_height_dip,
    })
}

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

fn snap_config_from_layout(cfg: &deskr_core::config::LayoutConfig) -> SnapConfig {
    SnapConfig {
        grid_step_dip: cfg.grid_step_dip,
        snap_to_grid: cfg.snap_to_grid,
        snap_to_edges: cfg.snap_to_edges,
        snap_to_boxes: cfg.snap_to_boxes,
        edge_threshold_dip: cfg.snap_threshold_dip,
        box_threshold_dip: cfg.snap_threshold_dip,
        box_gap_dip: cfg.box_gap_dip,
        ..SnapConfig::default()
    }
}

fn apply_move_or_resize_box(
    box_id: BoxId,
    new_origin: Option<(f32, f32)>,
    new_rect: Option<RectDip>,
    commit_on_release: bool,
    hctx: &mut HostInputContext<'_>,
) {
    let topo = active_topology_key(hctx.doc.state(), hctx.monitors);
    let Some(mut pl) = resolved_box_placement(hctx.doc, hctx.monitors, box_id).cloned() else {
        return;
    };
    let old_rect = pl.rect_dip;
    let work_area = monitor_work_area_dip(hctx.monitors, &pl.monitor_id);
    let snap = snap_config_from_layout(&hctx.config.layout);
    let res = if commit_on_release {
        let peers = collect_peer_rects(hctx.doc, hctx.monitors, box_id, &pl.monitor_id);
        match (new_origin, new_rect) {
            (Some(origin), _) => move_box(box_id, &mut pl, origin, work_area, &peers, &snap),
            (_, Some(rect)) => resize_box(box_id, &mut pl, rect, work_area, &peers, &snap),
            _ => return,
        }
    } else {
        match (new_origin, new_rect) {
            (Some(origin), _) => move_box_live(box_id, &mut pl, origin, work_area, &snap),
            (_, Some(rect)) => resize_box_live(box_id, &mut pl, rect, work_area, &snap),
            _ => return,
        }
    };
    if res.is_err() || (!commit_on_release && pl.rect_dip == old_rect) {
        return;
    }
    pl.maximized = false;
    pl.restore_rect_dip = None;
    if hctx.doc.set_box_placement(topo.as_ref(), box_id, pl.clone()).is_ok() {
        hctx.cached_placements.insert(box_id, pl);
        hctx.render.anim.snap_geometry_for(box_id);
        if commit_on_release {
            hctx.persistence.mark_dirty(hctx.now_mono);
            hctx.render.mark_box_dirty(box_id);
        } else if new_origin.is_some() {
            hctx.render.mark_box_moved(box_id);
        } else {
            hctx.render.mark_box_dirty(box_id);
        }
    }
}

fn monitor_work_area_dip(monitors: &[MonitorDescriptor], monitor_id: &str) -> RectDip {
    let mon = monitors
        .iter()
        .find(|m| m.stable_id == monitor_id)
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first());
    mon.map_or(RectDip::new(0.0, 0.0, 1920.0, 1040.0), |m| {
        RectDip::new(
            0.0,
            0.0,
            px_to_dip(m.work_area_px.width.max(1), m.dpi),
            px_to_dip(m.work_area_px.height.max(1), m.dpi),
        )
    })
}

fn collect_peer_rects(
    doc: &DesktopDocument,
    monitors: &[MonitorDescriptor],
    box_id: BoxId,
    monitor_id: &str,
) -> Vec<RectDip> {
    doc.state()
        .boxes
        .iter()
        .filter(|b| b.id != box_id)
        .filter_map(|b| resolved_box_placement(doc, monitors, b.id))
        .filter(|p| p.monitor_id == monitor_id)
        .map(|p| p.rect_dip)
        .collect()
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

fn commit_rename(box_id: BoxId, item_id: ItemId, new_name: String, hctx: &mut HostInputContext<'_>) {
    if let Some(old_path) = hctx.doc.state().items.get(&item_id).map(|i| PathBuf::from(&i.path))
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
    let Some(tab) = hctx.doc.state().boxes.iter().find(|b| b.id == box_id)
        .and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab)) else { return; };
    let tab_id = tab.id;
    if matches!(tab.source, TabSource::Manual) {
        crate::host_item_drag::return_items_to_desktop(box_id, tab_id, items, None, hctx);
    } else {
        let paths: Vec<PathBuf> = items.iter()
            .filter_map(|id| hctx.doc.state().items.get(id).map(|i| PathBuf::from(&i.path))).collect();
        let _ = WindowsShellOps.recycle_items(&paths);
    }
}

#[cfg(test)]
#[path = "host_input_tests.rs"]
mod tests;
