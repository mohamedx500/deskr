//! Monitor topology placement resolution and DPI coordinate conversion helpers.

use std::collections::BTreeMap;

use crate::layout::{
    BoxPlacement, MonitorDescriptor, MonitorTopologyKey, RectDip, RectI32, SnapConfig,
    snap_box_rect,
};
use crate::model::BoxId;
use crate::snapshot::WorkspaceState;

/// Converts physical pixels to DIPs at the given monitor `dpi` (`96` = 100%).
#[must_use]
pub fn px_to_dip(px: i32, dpi: u32) -> f32 {
    let eff = dpi.max(96) as f32;
    (px as f32) * 96.0 / eff
}

/// Converts DIPs to rounded physical pixels at the given monitor `dpi` (`96` = 100%).
#[must_use]
pub fn dip_to_px(dip: f32, dpi: u32) -> i32 {
    if !dip.is_finite() {
        return 0;
    }
    let eff = dpi.max(96) as f32;
    (dip * eff / 96.0).round() as i32
}

/// Converts a monitor-relative DIP box placement to virtual-screen physical pixel coordinates `(x, y, w, h)`.
#[must_use]
pub fn placement_to_screen_px(
    placement: &BoxPlacement,
    monitor: &MonitorDescriptor,
) -> (i32, i32, i32, i32) {
    let x = monitor.work_area_px.x + dip_to_px(placement.rect_dip.x, monitor.dpi);
    let y = monitor.work_area_px.y + dip_to_px(placement.rect_dip.y, monitor.dpi);
    let w = dip_to_px(placement.rect_dip.width, monitor.dpi).max(1);
    let h = dip_to_px(placement.rect_dip.height, monitor.dpi).max(1);
    (x, y, w, h)
}

/// Resolves box placements for `monitors`:
/// 1. Exact [`MonitorTopologyKey`] match in `state.topology_layouts`,
/// 2. Same `stable_id` set fallback (so taskbar auto-hide / DPI tweaks preserve layouts),
/// 3. `state.default_layouts` (or synthesized defaults) clamped cleanly inside each monitor's work area.
#[must_use]
pub fn resolve_topology_placements(
    state: &WorkspaceState,
    monitors: &[MonitorDescriptor],
    snap_cfg: &SnapConfig,
) -> BTreeMap<BoxId, BoxPlacement> {
    if monitors.is_empty() {
        return state.default_layouts.clone();
    }
    let key = MonitorTopologyKey::from_monitors(monitors);
    let matched = state
        .topology_layouts
        .get(&key)
        .or_else(|| find_same_stable_id_topology(state, monitors))
        .unwrap_or(&state.default_layouts);

    let fallback_monitor = key.primary_or_first().unwrap_or(&monitors[0]);
    let mut out = BTreeMap::new();
    for (idx, dbox) in state.boxes.iter().enumerate() {
        let mut placement = matched
            .get(&dbox.id)
            .or_else(|| state.default_layouts.get(&dbox.id))
            .cloned()
            .unwrap_or_else(|| synthesized_placement(fallback_monitor, idx));
        let target_mon = monitors
            .iter()
            .find(|m| m.stable_id == placement.monitor_id)
            .unwrap_or(fallback_monitor);
        placement.monitor_id = target_mon.stable_id.clone();
        placement.rect_dip = clamp_to_monitor_work_area(placement.rect_dip, target_mon, snap_cfg);
        out.insert(dbox.id, placement);
    }
    out
}

fn find_same_stable_id_topology<'a>(
    state: &'a WorkspaceState,
    monitors: &[MonitorDescriptor],
) -> Option<&'a BTreeMap<BoxId, BoxPlacement>> {
    let mut target_ids: Vec<&str> = monitors.iter().map(|m| m.stable_id.as_str()).collect();
    target_ids.sort_unstable();
    state
        .topology_layouts
        .iter()
        .find(|(k, _)| {
            let mut candidate_ids: Vec<&str> =
                k.monitors().iter().map(|m| m.stable_id.as_str()).collect();
            candidate_ids.sort_unstable();
            candidate_ids == target_ids
        })
        .map(|(_, placements)| placements)
}

fn clamp_to_monitor_work_area(
    rect_dip: RectDip,
    monitor: &MonitorDescriptor,
    snap_cfg: &SnapConfig,
) -> RectDip {
    let work = work_area_dip(monitor.work_area_px, monitor.dpi);
    let clamp_only = SnapConfig {
        snap_to_grid: false,
        snap_to_edges: false,
        snap_to_boxes: false,
        ..*snap_cfg
    };
    snap_box_rect(rect_dip, work, &[], &clamp_only)
}

fn work_area_dip(work_area_px: RectI32, dpi: u32) -> RectDip {
    RectDip {
        x: 0.0,
        y: 0.0,
        width: px_to_dip(work_area_px.width.max(1), dpi),
        height: px_to_dip(work_area_px.height.max(1), dpi),
    }
}

fn synthesized_placement(monitor: &MonitorDescriptor, idx: usize) -> BoxPlacement {
    let offset = (idx as f32) * 28.0;
    BoxPlacement {
        monitor_id: monitor.stable_id.clone(),
        rect_dip: RectDip {
            x: 32.0 + offset,
            y: 32.0 + offset,
            width: 320.0,
            height: 240.0,
        },
        z_order: idx as u32,
        frozen: false,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BoxId, TabId, TabSort};
    use crate::snapshot::{DesktopBox, TitleVisibility};
    use crate::tabs::{DesktopTab, TabSource, ViewMode};

    fn mon(id: &str, work_h: i32, dpi: u32, primary: bool) -> MonitorDescriptor {
        MonitorDescriptor {
            stable_id: id.to_owned(),
            bounds_px: RectI32 {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            work_area_px: RectI32 {
                x: 0,
                y: 0,
                width: 1920,
                height: work_h,
            },
            dpi,
            is_primary: primary,
        }
    }

    fn state_with_box() -> (WorkspaceState, BoxId) {
        let mut st = WorkspaceState::default();
        let box_id = BoxId(1);
        let tab_id = TabId(1);
        st.next_box_id = 2;
        st.next_tab_id = 2;
        st.boxes.push(DesktopBox {
            id: box_id,
            title: "Docs".to_owned(),
            tabs: vec![DesktopTab {
                id: tab_id,
                name: "All".to_owned(),
                source: TabSource::Manual,
                sort: TabSort::default(),
                view: ViewMode::default(),
                item_ids: Vec::new(),
            }],
            active_tab: tab_id,
            title_visibility: TitleVisibility::default(),
            opacity: 0.85,
            away_opacity: 0.45,
            color_rgb: None,
            title_font_family: None,
            title_font_size_dip: None,
            auto_rollup: false,
        });
        st.default_layouts.insert(
            box_id,
            BoxPlacement {
                monitor_id: "MON-A".to_owned(),
                rect_dip: RectDip {
                    x: 40.0,
                    y: 40.0,
                    width: 300.0,
                    height: 220.0,
                },
                z_order: 0,
                frozen: false,
                rolled_up: false,
                visible: true,
                ..BoxPlacement::default()
            },
        );
        (st, box_id)
    }

    #[test]
    fn resolves_exact_then_stable_id_fallback_then_default_and_clamps() {
        let (mut state, box_id) = state_with_box();
        let m_orig = mon("MON-A", 1032, 96, true);
        let key = MonitorTopologyKey::from_monitors(std::slice::from_ref(&m_orig));
        let saved_placement = BoxPlacement {
            monitor_id: "MON-A".to_owned(),
            rect_dip: RectDip {
                x: 900.0,
                y: 850.0,
                width: 300.0,
                height: 200.0,
            },
            z_order: 1,
            frozen: false,
            rolled_up: false,
            visible: true,
            ..BoxPlacement::default()
        };
        let mut topo_map = BTreeMap::new();
        topo_map.insert(box_id, saved_placement.clone());
        state.topology_layouts.insert(key, topo_map);

        // 1. Exact topology match
        let exact = resolve_topology_placements(&state, &[m_orig], &SnapConfig::default());
        assert_eq!(exact[&box_id].rect_dip.x, 900.0);

        // 2. Taskbar auto-hide / DPI tweak changes work_area_px & dpi, but same stable_id
        let m_tweaked = mon("MON-A", 1080, 144, true);
        let fallback = resolve_topology_placements(&state, &[m_tweaked], &SnapConfig::default());
        assert_eq!(fallback[&box_id].rect_dip.x, 900.0);
        // At 144 DPI, 1080px = 720 DIP tall, so y=850 height=200 clamps to y=520.0
        assert!((fallback[&box_id].rect_dip.y - 520.0).abs() < 0.1);

        // 3. Unknown monitor falls back to default_layouts & reassigns monitor_id
        let m_other = mon("MON-B", 1032, 96, true);
        let unknown = resolve_topology_placements(&state, &[m_other], &SnapConfig::default());
        assert_eq!(unknown[&box_id].monitor_id, "MON-B");
        assert_eq!(unknown[&box_id].rect_dip.x, 40.0);
    }

    #[test]
    fn px_dip_roundtrip_scales_cleanly() {
        assert!((px_to_dip(144, 144) - 96.0).abs() < 0.01);
        assert_eq!(dip_to_px(96.0, 144), 144);
    }

    #[test]
    fn duplicate_stable_id_two_monitors_does_not_match_one_monitor_topology() {
        let (mut state, box_id) = state_with_box();
        let single_dup = mon("DUP", 1032, 96, true);
        let key_single = MonitorTopologyKey::from_monitors(std::slice::from_ref(&single_dup));
        let mut topo_map = BTreeMap::new();
        topo_map.insert(
            box_id,
            BoxPlacement {
                monitor_id: "DUP".to_owned(),
                rect_dip: RectDip {
                    x: 888.0,
                    y: 40.0,
                    width: 300.0,
                    height: 220.0,
                },
                z_order: 0,
                frozen: false,
                rolled_up: false,
                visible: true,
                ..BoxPlacement::default()
            },
        );
        state.topology_layouts.insert(key_single, topo_map);

        let two_dups = [mon("DUP", 1032, 96, true), mon("DUP", 1032, 120, false)];
        let resolved = resolve_topology_placements(&state, &two_dups, &SnapConfig::default());
        assert_eq!(resolved[&box_id].rect_dip.x, 40.0);
    }
}
