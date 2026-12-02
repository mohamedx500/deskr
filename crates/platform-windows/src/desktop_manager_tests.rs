//! Unit and live Win32 Z-order tests for `WindowsDesktopManager` and `LiveWallpaper` stacking.

use std::collections::BTreeMap;

use deskr_core::BoxId;
use deskr_platform::SurfacePresentationMode;

use super::{
    DesktopZLayerEntry, WindowsDesktopManager, compute_desktop_z_order_pin_sequence,
    compute_desktop_z_order_pin_sequence_full,
};
use crate::desktop_window::DesktopWindowConfig;

#[test]
fn desktop_z_order_places_live_wallpaper_and_overlay_strictly_below_widgets_and_boxes() {
    let seq = compute_desktop_z_order_pin_sequence(
        &[BoxId(1), BoxId(2)],
        &[BoxId(10), BoxId(11)],
        true,
        true,
    );
    assert_eq!(
        seq,
        vec![
            DesktopZLayerEntry::Box(BoxId(2)),
            DesktopZLayerEntry::Box(BoxId(1)),
            DesktopZLayerEntry::Widget(BoxId(11)),
            DesktopZLayerEntry::Widget(BoxId(10)),
            DesktopZLayerEntry::UnboxedOverlay,
            DesktopZLayerEntry::Backdrop,
        ]
    );
    let full = compute_desktop_z_order_pin_sequence_full(
        &[BoxId(1)],
        &[BoxId(10)],
        true,
        true,
        true,
    );
    assert_eq!(
        full,
        vec![
            DesktopZLayerEntry::Box(BoxId(1)),
            DesktopZLayerEntry::Widget(BoxId(10)),
            DesktopZLayerEntry::UnboxedOverlay,
            DesktopZLayerEntry::Backdrop,
            DesktopZLayerEntry::LiveWallpaper,
        ]
    );
}

fn z_order_positions(targets: &[isize]) -> BTreeMap<isize, usize> {
    use windows::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetTopWindow, GetWindow};
    let mut pos = BTreeMap::new();
    let mut idx = 0usize;
    // SAFETY: `GetTopWindow(None)` and `GetWindow(GW_HWNDNEXT)` read desktop Z-order.
    let mut cur = unsafe { GetTopWindow(None) }.ok();
    while let Some(h) = cur {
        let raw = h.0 as isize;
        if targets.contains(&raw) {
            pos.insert(raw, idx);
        }
        idx += 1;
        // SAFETY: Walks next sibling top-level window in Z-order.
        cur = unsafe { GetWindow(h, GW_HWNDNEXT) }
            .ok()
            .filter(|n| !n.0.is_null());
    }
    pos
}

#[test]
fn live_win32_z_order_keeps_box_above_widget_above_unboxed_overlay() {
    let root = crate::desktop_hierarchy::detect_desktop_hierarchy()
        .map_or(0, |h| h.desktop_root_hwnd);
    let mk_cfg = |title: &str| DesktopWindowConfig {
        title: title.to_owned(),
        x: -32_000,
        y: -32_000,
        width: 120,
        height: 120,
        presentation: SurfacePresentationMode::LayeredBitmap,
        corner_radius_px: 0,
    };
    let (mut boxes_mgr, mut widgets_mgr) = (
        WindowsDesktopManager::new(None, None),
        WindowsDesktopManager::new(None, None),
    );
    boxes_mgr
        .sync_boxes(root, &[(BoxId(1), mk_cfg("deskr_ztest_box"))])
        .expect("box");
    let ov_hwnd = boxes_mgr
        .sync_unboxed_overlay(root, Some(&mk_cfg("deskr_ztest_ov")), Vec::new())
        .expect("ov")
        .expect("ov hwnd");
    widgets_mgr
        .sync_boxes(root, &[(BoxId(2), mk_cfg("deskr_ztest_widget"))])
        .expect("widget");
    let box_hwnd = boxes_mgr.get(BoxId(1)).expect("box win").raw_hwnd();
    let wid_hwnd = widgets_mgr.get(BoxId(2)).expect("wid win").raw_hwnd();

    boxes_mgr.pin_boxes_only(&[BoxId(1)]);
    widgets_mgr.pin_all_windows_bottom();
    boxes_mgr.pin_unboxed_overlay_bottom();

    let ov_win = boxes_mgr.unboxed_overlay().expect("ov win");
    ov_win.set_visible(true);
    assert!(ov_win.probe_mouse_no_activate());
    ov_win.set_visible(false);
    ov_win.set_visible(true);

    let pos = z_order_positions(&[box_hwnd, wid_hwnd, ov_hwnd]);
    let (z_box, z_wid, z_ov) = (pos[&box_hwnd], pos[&wid_hwnd], pos[&ov_hwnd]);
    assert!(z_box < z_wid, "expected box ({z_box}) above widget ({z_wid})");
    assert!(z_wid < z_ov, "expected widget ({z_wid}) above overlay ({z_ov})");
}
