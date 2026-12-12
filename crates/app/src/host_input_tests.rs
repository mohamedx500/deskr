use std::collections::BTreeMap;
use std::time::Duration;

use deskr_core::{
    BoxPlacement, Config, DesktopDocument, HotkeyAction, MonitorDescriptor, MotionConfig, RectDip,
    RectI32, ViewMode, compute_item_slots,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_platform::{HostInputEvent, KeyModifiers, VirtualKey};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;

use super::*;
use crate::host_dnd::HostDndCoordinator;
use crate::host_hotkeys::build_global_hotkey_bindings;
use crate::host_input::{coalesce_host_inputs, create_default_box, handle_box_keydown};
use crate::host_render::HostRenderState;
use crate::host_unboxed::HostUnboxedState;

fn test_mon() -> MonitorDescriptor {
    MonitorDescriptor {
        stable_id: "MON-1".into(),
        bounds_px: RectI32::new(0, 0, 1920, 1080),
        work_area_px: RectI32::new(0, 0, 1920, 1032),
        dpi: 96,
        is_primary: true,
    }
}

struct TestHarness {
    doc: DesktopDocument,
    config: Config,
    motion: MotionConfig,
    persistence: DebouncedPersistence,
    boxes_visible: bool,
    layout_dirty: bool,
    shutdown: bool,
    restore: bool,
    monitors: Vec<MonitorDescriptor>,
    cached_placements: BTreeMap<BoxId, BoxPlacement>,
    manager: WindowsDesktopManager,
    renderer: D2dRenderer,
    render: HostRenderState,
    unboxed: HostUnboxedState,
    dnd: HostDndCoordinator,
}

impl TestHarness {
    fn new(doc: DesktopDocument, config: Config) -> Self {
        let render = HostRenderState::new(&config, std::env::temp_dir(), "Win11".into(), None);
        Self {
            doc,
            config,
            motion: MotionConfig::default(),
            persistence: DebouncedPersistence::default(),
            boxes_visible: true,
            layout_dirty: false,
            shutdown: false,
            restore: false,
            monitors: vec![test_mon()],
            cached_placements: BTreeMap::new(),
            manager: WindowsDesktopManager::new(None, None),
            renderer: D2dRenderer::default(),
            render,
            unboxed: HostUnboxedState::default(),
            dnd: HostDndCoordinator::default(),
        }
    }

    fn ctx(&mut self) -> HostInputContext<'_> {
        HostInputContext {
            doc: &mut self.doc,
            config: &mut self.config,
            motion: &self.motion,
            persistence: &mut self.persistence,
            boxes_visible: &mut self.boxes_visible,
            layout_dirty: &mut self.layout_dirty,
            shutdown_requested: &mut self.shutdown,
            restore_defaults_requested: &mut self.restore,
            monitors: &self.monitors,
            cached_placements: &mut self.cached_placements,
            manager: &self.manager,
            renderer: &mut self.renderer,
            render: &mut self.render,
            unboxed: &mut self.unboxed,
            dnd: &mut self.dnd,
            tray: None,
            now_mono: Duration::from_secs(1),
            now_epoch_secs: 100,
        }
    }
}

#[test]
fn move_tracks_1to1_without_mid_drag_snap_or_io_and_snaps_on_release() {
    let mut doc = DesktopDocument::new(4);
    let (b1, _) = doc
        .create_box("A", "Main", BoxPlacement::default())
        .expect("b1");
    let _ = doc
        .create_box(
            "B",
            "Main",
            BoxPlacement {
                rect_dip: RectDip::new(400.0, 32.0, 220.0, 240.0),
                ..BoxPlacement::default()
            },
        )
        .expect("b2");
    let mut h = TestHarness::new(doc, Config::default());
    h.render.dirty_all = false;

    {
        let mut hctx = h.ctx();
        // Live drag frame: unquantized 1:1 tracking, zero layout_dirty, zero persistence dirty.
        apply_box_action(
            b1,
            BoxInteractionAction::MoveBox {
                box_id: b1,
                new_origin: (68.0, 34.0),
            },
            &mut hctx,
        );
        assert!(!*hctx.layout_dirty);
        assert!(!hctx.persistence.is_dirty());
        assert_eq!(hctx.doc.state().default_layouts[&b1].rect_dip.x, 68.0);
        assert!(hctx.render.move_only_boxes.contains(&b1));
        assert!(!hctx.render.dirty_boxes.contains(&b1));

        // Release commit: applies configured snap + marks persistence dirty once.
        apply_box_action(
            b1,
            BoxInteractionAction::FinishBoxDrag {
                box_id: b1,
                final_rect: RectDip::new(68.0, 34.0, 320.0, 240.0),
                is_move: true,
            },
            &mut hctx,
        );
        assert!(hctx.persistence.is_dirty());
        assert_eq!(hctx.doc.state().default_layouts[&b1].rect_dip.x, 72.0);
    }

    h.layout_dirty = false;
    {
        let mut hctx = h.ctx();
        apply_box_action(b1, BoxInteractionAction::ToggleRollup(b1), &mut hctx);
        assert!(*hctx.layout_dirty);
        assert!(hctx.doc.state().default_layouts[&b1].rolled_up);
    }
}

#[test]
fn resize_tracks_live_without_layout_dirty_and_commits_on_release() {
    let mut doc = DesktopDocument::new(4);
    let (b1, _) = doc
        .create_box("A", "Main", BoxPlacement::default())
        .expect("b1");
    let mut h = TestHarness::new(doc, Config::default());
    let narrow = compute_item_slots(
        RectDip::new(8.0, 68.0, 180.0, 200.0),
        6,
        &ViewMode::default(),
        0.0,
        false,
    );
    {
        let mut hctx = h.ctx();
        apply_box_action(
            b1,
            BoxInteractionAction::ResizeBox {
                box_id: b1,
                new_rect: RectDip::new(72.0, 32.0, 481.5, 260.0),
            },
            &mut hctx,
        );
        assert!(!*hctx.layout_dirty);
        assert!(!hctx.persistence.is_dirty());
        assert!((hctx.doc.state().default_layouts[&b1].rect_dip.width - 481.5).abs() < 0.01);

        apply_box_action(
            b1,
            BoxInteractionAction::FinishBoxDrag {
                box_id: b1,
                final_rect: RectDip::new(72.0, 32.0, 481.5, 260.0),
                is_move: false,
            },
            &mut hctx,
        );
        assert!(hctx.persistence.is_dirty());
    }
    let wide = compute_item_slots(
        RectDip::new(8.0, 68.0, 458.0, 200.0),
        6,
        &ViewMode::default(),
        0.0,
        false,
    );
    assert!(wide[1].rect_dip.y < narrow[2].rect_dip.y);
}

#[test]
fn coalesces_high_polling_rate_pointer_moves_and_uses_screen_px_delta() {
    let mut raw = Vec::new();
    for i in 1..=50 {
        raw.push(HostInputEvent::PointerMovedBox {
            box_id: BoxId(1),
            x_dip: i as f32,
            y_dip: i as f32,
            screen_px: Some((100 + i, 200 + i)),
            modifiers: KeyModifiers::default(),
        });
    }
    raw.push(HostInputEvent::MouseUpBox {
        box_id: BoxId(1),
        button: deskr_platform::MouseButton::Left,
        x_dip: 50.0,
        y_dip: 50.0,
        screen_px: Some((150, 250)),
        modifiers: KeyModifiers::default(),
    });
    let coalesced = coalesce_host_inputs(raw);
    assert_eq!(coalesced.len(), 2);
    assert!(matches!(
        coalesced[0],
        HostInputEvent::PointerMovedBox {
            screen_px: Some((150, 250)),
            ..
        }
    ));

    let mut doc = DesktopDocument::new(4);
    let (b1, _) = doc
        .create_box("A", "Main", BoxPlacement::default())
        .expect("b1");
    let mut h = TestHarness::new(doc, Config::default());
    let hctx = h.ctx();
    let pt = cursor_monitor_dip(&hctx, b1, 999.0, 999.0, Some((150, 250)));
    assert!((pt.x - 150.0).abs() < 0.01);
    assert!((pt.y - 250.0).abs() < 0.01);
}

#[test]
fn quick_filter_focus_skips_bare_ctrl_f_globally_and_honors_custom_in_box_chord() {
    let mut cfg = Config::default();
    let default_bindings = build_global_hotkey_bindings(&cfg);
    assert!(
        !default_bindings
            .iter()
            .any(|(a, _)| *a == HotkeyAction::QuickFilterFocus)
    );

    cfg.hotkeys.quick_filter_focus = "Ctrl+Alt+F".into();
    let custom_bindings = build_global_hotkey_bindings(&cfg);
    assert!(
        custom_bindings
            .iter()
            .any(|(a, _)| *a == HotkeyAction::QuickFilterFocus)
    );

    let mut doc = DesktopDocument::new(4);
    let (box_id, _) = doc
        .create_box("Box", "Main", BoxPlacement::default())
        .expect("box");
    cfg.hotkeys.quick_filter_focus = "Ctrl+K".into();
    let mut h = TestHarness::new(doc, cfg);
    let mut hctx = h.ctx();

    handle_box_keydown(
        box_id,
        VirtualKey::Other(u16::from(b'K')),
        KeyModifiers {
            ctrl: true,
            shift: false,
            alt: false,
        },
        &mut hctx,
    );
    assert!(hctx.render.interactions[&box_id].filter_focused);
}

#[test]
fn create_default_box_unhides_boxes_marks_layout_dirty_and_increments_titles() {
    let mut h = TestHarness::new(DesktopDocument::new(4), Config::default());
    h.boxes_visible = false;
    {
        let mut hctx = h.ctx();
        create_default_box(&mut hctx);
    }
    assert!(h.boxes_visible);
    assert!(h.layout_dirty);
    assert_eq!(h.doc.state().boxes.len(), 1);
    assert!(h.doc.state().boxes[0].title.ends_with(" 1"));

    h.layout_dirty = false;
    {
        let mut hctx = h.ctx();
        create_default_box(&mut hctx);
    }
    assert!(h.layout_dirty);
    assert_eq!(h.doc.state().boxes.len(), 2);
    assert!(h.doc.state().boxes[1].title.ends_with(" 2"));
}

#[test]
fn quick_add_tab_switches_starts_rename_and_marks_workspace_changed() {
    let mut doc = DesktopDocument::new(4);
    let (b1, _t1) = doc
        .create_box("Work", "Main", BoxPlacement::default())
        .expect("b1");
    let mut h = TestHarness::new(doc, Config::default());
    {
        let mut hctx = h.ctx();
        apply_box_action(b1, BoxInteractionAction::AddTab(b1), &mut hctx);
        assert!(hctx.render.workspace_changed);
        assert!(hctx.persistence.is_dirty());
        let dbox = &hctx.doc.state().boxes[0];
        assert_eq!(dbox.tabs.len(), 2);
        assert_eq!(dbox.tabs[1].name, "Tab 2");
        assert_eq!(dbox.active_tab, dbox.tabs[1].id);
        let ren = hctx.render.interactions[&b1]
            .tab_rename
            .as_ref()
            .expect("inline tab rename active");
        assert_eq!(ren.tab_id, dbox.tabs[1].id);
        assert!(ren.select_all);

        let tid = dbox.tabs[1].id;
        hctx.render.workspace_changed = false;
        apply_box_action(
            b1,
            BoxInteractionAction::CommitTabRename {
                tab_id: tid,
                new_name: "Docs".into(),
            },
            &mut hctx,
        );
        assert_eq!(hctx.doc.state().boxes[0].tabs[1].name, "Docs");
        assert!(hctx.render.workspace_changed);
    }
}

#[test]
fn double_click_desktop_toggles_repeatably_between_overlay_and_backdrop() {
    let mut doc = DesktopDocument::new(4);
    let _ = doc
        .create_box("Desk", "Main", BoxPlacement::default())
        .expect("box");
    let mut cfg = Config::default();
    cfg.boxes.double_click_desktop_toggles = true;
    let mut h = TestHarness::new(doc, cfg);
    let (tx, rx) = std::sync::mpsc::channel();
    for cycle in 0..4 {
        assert!(
            h.boxes_visible,
            "cycle {cycle}: expected visible before hide"
        );
        tx.send(HostInputEvent::OverlayDoubleClick {
            x_dip: 10.0,
            y_dip: 10.0,
        })
        .expect("send");
        {
            let mut hctx = h.ctx();
            crate::host_input::drain_host_inputs(&rx, &mut hctx);
        }
        assert!(
            !h.boxes_visible,
            "cycle {cycle}: expected hidden after 1st double-click"
        );
        assert!(h.layout_dirty);
        h.layout_dirty = false;

        tx.send(HostInputEvent::BackdropDoubleClick).expect("send");
        {
            let mut hctx = h.ctx();
            crate::host_input::drain_host_inputs(&rx, &mut hctx);
        }
        assert!(
            h.boxes_visible,
            "cycle {cycle}: expected visible after 2nd double-click"
        );
        assert!(h.layout_dirty);
        h.layout_dirty = false;
    }
}
