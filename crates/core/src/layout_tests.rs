use super::*;
use crate::tabs::ViewMode;

fn hd_work_area() -> RectDip {
    RectDip {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1032.0,
    }
}

#[test]
fn monitor_topology_key_is_order_independent() {
    let m1 = MonitorDescriptor {
        stable_id: "DISPLAY1".into(),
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
            height: 1032,
        },
        dpi: 96,
        is_primary: true,
    };
    let m2 = MonitorDescriptor {
        stable_id: "DISPLAY2".into(),
        bounds_px: RectI32 {
            x: 1920,
            y: 0,
            width: 2560,
            height: 1440,
        },
        work_area_px: RectI32 {
            x: 1920,
            y: 0,
            width: 2560,
            height: 1392,
        },
        dpi: 144,
        is_primary: false,
    };
    let k_ab = MonitorTopologyKey::from_monitors(&[m1.clone(), m2.clone()]);
    let k_ba = MonitorTopologyKey::from_monitors(&[m2, m1]);
    assert_eq!(k_ab, k_ba);
    assert_eq!(
        k_ab.primary_or_first().map(|m| m.stable_id.as_str()),
        Some("DISPLAY1")
    );
}

#[test]
fn snap_box_rect_honors_edges_peers_grid_and_clamping() {
    let area = hd_work_area();
    let cfg = SnapConfig::default();
    let peer = RectDip {
        x: 100.0,
        y: 100.0,
        width: 300.0,
        height: 240.0,
    };
    // Near peer right edge + gap (408.0).
    let snapped_peer = snap_box_rect(
        RectDip {
            x: 413.0,
            y: 103.0,
            width: 200.0,
            height: 180.0,
        },
        area,
        &[peer],
        &cfg,
    );
    assert_eq!(snapped_peer.x, 408.0);

    // Near work area edge (within 12 DIP) snaps cleanly to 0.0.
    let snapped_edge = snap_box_rect(
        RectDip {
            x: 7.0,
            y: 9.0,
            width: 50.0,
            height: 50.0,
        },
        area,
        &[],
        &cfg,
    );
    assert_eq!(snapped_edge.x, 0.0);
    assert_eq!(snapped_edge.y, 0.0);
    assert_eq!(snapped_edge.width, cfg.min_width_dip);
    assert_eq!(snapped_edge.height, cfg.min_height_dip);
}

#[test]
fn move_and_resize_reject_frozen_boxes() {
    let mut placement = BoxPlacement {
        monitor_id: "DISPLAY1".into(),
        rect_dip: RectDip {
            x: 40.0,
            y: 40.0,
            width: 320.0,
            height: 240.0,
        },
        z_order: 0,
        frozen: true,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    };
    let original = placement.rect_dip;
    assert_eq!(
        move_box(
            BoxId(1),
            &mut placement,
            (200.0, 200.0),
            hd_work_area(),
            &[],
            &SnapConfig::default()
        ),
        Err(CoreError::BoxFrozen(BoxId(1)))
    );
    assert_eq!(placement.rect_dip, original);
    assert_eq!(
        resize_box(
            BoxId(1),
            &mut placement,
            RectDip {
                x: 10.0,
                y: 10.0,
                width: 400.0,
                height: 300.0,
            },
            hd_work_area(),
            &[],
            &SnapConfig::default()
        ),
        Err(CoreError::BoxFrozen(BoxId(1)))
    );
    assert_eq!(placement.rect_dip, original);
}

#[test]
fn item_slots_and_visible_range_handle_rtl_and_scrolling() {
    let content = RectDip {
        x: 16.0,
        y: 40.0,
        width: 320.0,
        height: 200.0,
    };
    let view = ViewMode::default();
    let ltr = compute_item_slots(content, 40, &view, 0.0, false);
    let rtl = compute_item_slots(content, 40, &view, 0.0, true);
    assert_eq!(ltr.len(), 40);
    assert!(ltr[0].rect_dip.x < ltr[1].rect_dip.x);
    assert!(rtl[0].rect_dip.x > rtl[1].rect_dip.x);
    assert!((ltr[0].rect_dip.x - content.x).abs() < 0.001);
    assert!((rtl[0].rect_dip.right() - content.right()).abs() < 0.001);

    let visible = visible_item_range(content, 1000, &view, 180.0);
    assert!(!visible.is_empty());
    assert!(visible.start > 0);
    assert!(visible.end <= 1000);
}

#[test]
fn move_and_resize_box_live_track_unquantized_and_clamp_only() {
    let mut placement = BoxPlacement {
        monitor_id: "M1".into(),
        rect_dip: RectDip {
            x: 100.0,
            y: 100.0,
            width: 300.0,
            height: 200.0,
        },
        z_order: 0,
        frozen: false,
        ..BoxPlacement::default()
    };
    let work_area = RectDip {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1040.0,
    };
    let cfg = SnapConfig::default();
    assert!(move_box_live(BoxId(1), &mut placement, (101.25, 103.5), work_area, &cfg).is_ok());
    assert!((placement.rect_dip.x - 101.25).abs() < 0.001);
    assert!((placement.rect_dip.y - 103.5).abs() < 0.001);

    let resized = RectDip {
        x: 101.25,
        y: 103.5,
        width: 305.5,
        height: 211.25,
    };
    assert!(resize_box_live(BoxId(1), &mut placement, resized, work_area, &cfg).is_ok());
    assert!((placement.rect_dip.width - 305.5).abs() < 0.001);
    assert!((placement.rect_dip.height - 211.25).abs() < 0.001);

    // Work-area clamping still protects bounds.
    assert!(move_box_live(BoxId(1), &mut placement, (-50.0, 2000.0), work_area, &cfg).is_ok());
    assert!((placement.rect_dip.x - 0.0).abs() < 0.001);
    assert!((placement.rect_dip.bottom() - 1040.0).abs() < 0.001);
}
