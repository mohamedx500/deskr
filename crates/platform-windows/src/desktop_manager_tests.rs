//! Unit and live Win32 Z-order tests for `WindowsDesktopManager` and normal-app confinement.

use std::collections::BTreeMap;

use deskr_core::BoxId;
use deskr_platform::SurfacePresentationMode;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_TOP, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SetWindowPos, ShowWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
};
use windows::core::w;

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
    let full =
        compute_desktop_z_order_pin_sequence_full(&[BoxId(1)], &[BoxId(10)], true, true, true);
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

struct TestNormalAppWindow(HWND);

impl TestNormalAppWindow {
    fn create() -> Self {
        // SAFETY: Creates a standard unowned non-topmost normal app window (`STATIC` class).
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("deskr_normal_app_sim"),
                WS_OVERLAPPEDWINDOW,
                -32_000,
                -32_000,
                240,
                180,
                None,
                None,
                None,
                None,
            )
        }
        .expect("normal app hwnd");
        // SAFETY: Shows simulated normal app window without disrupting user focus.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Self(hwnd)
    }
}

impl Drop for TestNormalAppWindow {
    fn drop(&mut self) {
        // SAFETY: Destroys temporary test normal app window.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn make_ztest_cfg(title: &str) -> DesktopWindowConfig {
    DesktopWindowConfig {
        title: title.to_owned(),
        x: -32_000,
        y: -32_000,
        width: 120,
        height: 120,
        presentation: SurfacePresentationMode::LayeredBitmap,
        corner_radius_px: 0,
    }
}

fn attempt_external_raise(hwnd: isize) {
    // SAFETY: Simulated external raise attempt on our Box HWND — WM_WINDOWPOSCHANGING must clamp it!
    let _ = unsafe {
        SetWindowPos(
            HWND(hwnd as *mut _),
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

fn assert_desktop_z_order(
    pos: &BTreeMap<isize, usize>,
    app_hwnd: isize,
    box2_hwnd: isize,
    box1_hwnd: isize,
    wid_hwnd: isize,
    ov_hwnd: isize,
) {
    let (z_app, z_b2, z_b1, z_wid, z_ov) = (
        pos[&app_hwnd],
        pos[&box2_hwnd],
        pos[&box1_hwnd],
        pos[&wid_hwnd],
        pos[&ov_hwnd],
    );
    assert!(
        z_app < z_b2,
        "normal app ({z_app}) MUST stay above top Box ({z_b2})"
    );
    assert!(
        z_b2 < z_b1,
        "top Box ({z_b2}) MUST stay above lower Box ({z_b1})"
    );
    assert!(
        z_b1 < z_wid,
        "lower Box ({z_b1}) MUST stay above Widget ({z_wid})"
    );
    assert!(
        z_wid < z_ov,
        "Widget ({z_wid}) MUST stay above UnboxedOverlay ({z_ov})"
    );
}

#[test]
fn live_win32_z_order_keeps_normal_apps_above_boxes_above_widgets_above_overlay() {
    let _zlock = crate::desktop_zorder::lock_live_zorder_test();
    let root =
        crate::desktop_hierarchy::detect_desktop_hierarchy().map_or(0, |h| h.desktop_root_hwnd);
    let app = TestNormalAppWindow::create();
    let app_hwnd = app.0.0 as isize;
    let (mut boxes_mgr, mut widgets_mgr) = (
        WindowsDesktopManager::new(None, None),
        WindowsDesktopManager::new(None, None),
    );
    boxes_mgr
        .sync_boxes(
            root,
            &[
                (BoxId(1), make_ztest_cfg("deskr_ztest_box1")),
                (BoxId(2), make_ztest_cfg("deskr_ztest_box2")),
            ],
        )
        .expect("boxes");
    let ov_hwnd = boxes_mgr
        .sync_unboxed_overlay(root, Some(&make_ztest_cfg("deskr_ztest_ov")), Vec::new())
        .expect("ov")
        .expect("ov hwnd");
    widgets_mgr
        .sync_boxes(root, &[(BoxId(10), make_ztest_cfg("deskr_ztest_widget"))])
        .expect("widget");
    let box1_hwnd = boxes_mgr.get(BoxId(1)).expect("box1").raw_hwnd();
    let box2_hwnd = boxes_mgr.get(BoxId(2)).expect("box2").raw_hwnd();
    let wid_hwnd = widgets_mgr.get(BoxId(10)).expect("wid").raw_hwnd();

    attempt_external_raise(box1_hwnd);
    let ov_win = boxes_mgr.unboxed_overlay().expect("ov win");
    ov_win.set_visible(false);
    ov_win.set_visible(true);
    assert!(ov_win.probe_mouse_no_activate());

    boxes_mgr.restack_desktop_stack_atomic(&[BoxId(1), BoxId(2)], Some(&widgets_mgr), None);
    let pos = z_order_positions(&[app_hwnd, box2_hwnd, box1_hwnd, wid_hwnd, ov_hwnd]);
    assert_desktop_z_order(&pos, app_hwnd, box2_hwnd, box1_hwnd, wid_hwnd, ov_hwnd);
}

#[test]
fn unboxed_overlay_created_hidden_never_flashes_visible_and_pins_below_boxes() {
    let _zlock = crate::desktop_zorder::lock_live_zorder_test();
    let root =
        crate::desktop_hierarchy::detect_desktop_hierarchy().map_or(0, |h| h.desktop_root_hwnd);
    let mut mgr = WindowsDesktopManager::new(None, None);
    let specs = [
        (BoxId(1), make_ztest_cfg("deskr_hid_box1")),
        (BoxId(2), make_ztest_cfg("deskr_hid_box2")),
    ];
    let created = mgr.sync_boxes(root, &specs).expect("create boxes");
    assert_eq!(created, vec![BoxId(1), BoxId(2)]);
    let second = mgr.sync_boxes(root, &specs).expect("idempotent sync");
    assert!(second.is_empty());

    let ov_hwnd = mgr
        .sync_unboxed_overlay_with_visibility(
            root,
            Some(&make_ztest_cfg("deskr_hid_ov")),
            Vec::new(),
            false,
        )
        .expect("hidden ov")
        .expect("ov hwnd");
    let ov = mgr.unboxed_overlay().expect("ov");
    assert!(ov.is_valid_window());
    assert!(
        !ov.is_valid_and_visible(),
        "initially_visible=false must keep unpainted overlay hidden"
    );
    ov.set_visible(true);
    mgr.pin_auxiliary_below_boxes(None);
    let b1 = mgr.get(BoxId(1)).expect("b1").raw_hwnd();
    let b2 = mgr.get(BoxId(2)).expect("b2").raw_hwnd();
    let pos = z_order_positions(&[b2, b1, ov_hwnd]);
    assert!(
        pos[&b2] < pos[&ov_hwnd] && pos[&b1] < pos[&ov_hwnd],
        "expected boxes strictly above overlay, got b2={} b1={} ov={}",
        pos[&b2],
        pos[&b1],
        pos[&ov_hwnd]
    );
}

#[test]
fn validate_stack_indices_detects_box_drop_below_overlay_and_top_box_drift() {
    use crate::desktop_zorder::validate_stack_indices;

    // Valid: app(1) < box2(4) < box1(5) < wid(6) < ov(7) < bd(8) < progman(9)
    assert!(validate_stack_indices(
        true,
        Some(9),
        Some(1),
        &[(20, 4), (10, 5)],
        Some(20),
        &[6],
        Some(7),
        Some(8),
    ));
    // Box 1 dropped below overlay (idx 8 > ov 7) -> invalid!
    assert!(!validate_stack_indices(
        true,
        Some(9),
        Some(1),
        &[(20, 4), (10, 8)],
        None,
        &[6],
        Some(7),
        None,
    ));
    // Box 1 raised above normal app (idx 0 < app 1) -> invalid!
    assert!(!validate_stack_indices(
        true,
        Some(9),
        Some(1),
        &[(10, 0), (20, 4)],
        None,
        &[6],
        Some(7),
        Some(8),
    ));
    // Requested top box (10) is below sibling box (20) -> invalid!
    assert!(!validate_stack_indices(
        true,
        Some(9),
        Some(1),
        &[(20, 4), (10, 5)],
        Some(10),
        &[6],
        Some(7),
        Some(8),
    ));
}

#[test]
fn focus_and_external_raise_never_drop_box_behind_unboxed_overlay_even_before_restack() {
    let _zlock = crate::desktop_zorder::lock_live_zorder_test();
    let root =
        crate::desktop_hierarchy::detect_desktop_hierarchy().map_or(0, |h| h.desktop_root_hwnd);
    let app = TestNormalAppWindow::create();
    let app_hwnd = app.0.0 as isize;
    let (mut boxes_mgr, mut widgets_mgr) = (
        WindowsDesktopManager::new(None, None),
        WindowsDesktopManager::new(None, None),
    );
    boxes_mgr
        .sync_boxes(
            root,
            &[
                (BoxId(1), make_ztest_cfg("deskr_focus_box1")),
                (BoxId(2), make_ztest_cfg("deskr_focus_box2")),
            ],
        )
        .expect("boxes");
    let ov_hwnd = boxes_mgr
        .sync_unboxed_overlay(root, Some(&make_ztest_cfg("deskr_focus_ov")), Vec::new())
        .expect("ov")
        .expect("ov hwnd");
    widgets_mgr
        .sync_boxes(root, &[(BoxId(10), make_ztest_cfg("deskr_focus_wid"))])
        .expect("widget");
    boxes_mgr.restack_desktop_stack_atomic(&[BoxId(1), BoxId(2)], Some(&widgets_mgr), None);

    let box1_hwnd = boxes_mgr.get(BoxId(1)).expect("box1").raw_hwnd();
    let box2_hwnd = boxes_mgr.get(BoxId(2)).expect("box2").raw_hwnd();
    let wid_hwnd = widgets_mgr.get(BoxId(10)).expect("wid").raw_hwnd();

    // Simulate clicking/moving an item inside Box 1 (`SetFocus`) and an external `HWND_TOP` raise
    // WITHOUT calling `restack_desktop_stack_atomic` afterward.
    attempt_external_raise(box1_hwnd);
    // SAFETY: `box1_hwnd` is our own test window on this thread.
    let _ = unsafe { SetFocus(Some(HWND(box1_hwnd as *mut _))) };

    let pos = z_order_positions(&[app_hwnd, box2_hwnd, box1_hwnd, wid_hwnd, ov_hwnd]);
    assert_desktop_z_order(&pos, app_hwnd, box2_hwnd, box1_hwnd, wid_hwnd, ov_hwnd);
    assert!(
        boxes_mgr.is_desktop_stack_z_order_valid(root, Some(BoxId(2)), Some(&widgets_mgr), None),
        "stack must remain strictly valid with zero drift after SetFocus / external raise"
    );
}
