//! Monitor topology placement lookup, drag-context construction, and move/resize snapping helpers.
#![cfg(windows)]

use deskr_core::{
    BoxId, BoxPlacement, DesktopDocument, MonitorDescriptor, MonitorTopologyKey, RectDip,
    SnapConfig, WorkspaceState, move_box, move_box_live, px_to_dip, resize_box, resize_box_live,
};
use deskr_features::box_interaction::BoxDragContext;
use deskr_ui_kit::{LayoutDirection, Point};

use crate::host_input::HostInputContext;

pub(crate) fn active_topology_key(
    state: &WorkspaceState,
    monitors: &[MonitorDescriptor],
) -> Option<MonitorTopologyKey> {
    if monitors.is_empty() {
        return None;
    }
    let key = MonitorTopologyKey::from_monitors(monitors);
    if state.topology_layouts.contains_key(&key) {
        return Some(key);
    }
    let mut target_ids: Vec<&str> = monitors.iter().map(|m| m.stable_id.as_str()).collect();
    target_ids.sort_unstable();
    state
        .topology_layouts
        .keys()
        .find(|cand| {
            let mut ids: Vec<&str> = cand
                .monitors()
                .iter()
                .map(|m| m.stable_id.as_str())
                .collect();
            ids.sort_unstable();
            ids == target_ids
        })
        .cloned()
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

pub(super) fn apply_move_or_resize_box(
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
    if hctx
        .doc
        .set_box_placement(topo.as_ref(), box_id, pl.clone())
        .is_ok()
    {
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
