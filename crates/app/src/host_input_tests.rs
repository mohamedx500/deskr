use std::time::Duration;

use deskr_core::{
    BoxPlacement, Config, DesktopDocument, HotkeyAction, MonitorDescriptor, MotionConfig, RectDip,
    RectI32, ViewMode, compute_item_slots,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_platform::{KeyModifiers, VirtualKey};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;

use super::*;
use crate::host_dnd::HostDndCoordinator;
use crate::host_hotkeys::build_global_hotkey_bindings;
use crate::host_input::{create_default_box, handle_box_keydown};
use crate::host_render::HostRenderState;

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
    manager: WindowsDesktopManager,
    renderer: D2dRenderer,
    render: HostRenderState,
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
            manager: WindowsDesktopManager::new(None, None),
            renderer: D2dRenderer::default(),
            render,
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
            manager: &self.manager,
            backdrop_hwnd: None,
            renderer: &mut self.renderer,
            render: &mut self.render,
            dnd: &mut self.dnd,
            tray: None,
            now_mono: Duration::from_secs(1),
            now_epoch_secs: 100,
        }
    }
}

#[test]
fn move_and_rollup_dirty_layout_and_snap() {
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

    {
        let mut hctx = h.ctx();
        apply_box_action(
            b1,
            BoxInteractionAction::MoveBox {
                box_id: b1,
                new_origin: (68.0, 34.0),
            },
            &mut hctx,
        );
        assert!(*hctx.layout_dirty);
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
fn resize_dirties_layout_and_reflows_columns() {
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
                new_rect: RectDip::new(72.0, 32.0, 480.0, 260.0),
            },
            &mut hctx,
        );
        assert!(*hctx.layout_dirty);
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
