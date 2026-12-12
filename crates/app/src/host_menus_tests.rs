use std::collections::BTreeMap;
use std::time::Duration;

use deskr_core::{BoxPlacement, Config, DesktopDocument, MonitorDescriptor, MotionConfig, RectI32};
use deskr_features::persistence::DebouncedPersistence;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;

use super::*;
use crate::host_dnd::HostDndCoordinator;
use crate::host_render::HostRenderState;

fn test_monitors() -> Vec<MonitorDescriptor> {
    vec![
        MonitorDescriptor {
            stable_id: "MON-1".into(),
            bounds_px: RectI32::new(0, 0, 1920, 1080),
            work_area_px: RectI32::new(0, 0, 1920, 1032),
            dpi: 96,
            is_primary: true,
        },
        MonitorDescriptor {
            stable_id: "MON-2".into(),
            bounds_px: RectI32::new(1920, 0, 2160, 1440),
            work_area_px: RectI32::new(1920, 0, 2160, 1440),
            dpi: 144,
            is_primary: false,
        },
    ]
}

struct MenuTestHarness {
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
    unboxed: crate::host_unboxed::HostUnboxedState,
    dnd: HostDndCoordinator,
}

impl MenuTestHarness {
    fn new(doc: DesktopDocument) -> Self {
        let config = Config::default();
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
            monitors: test_monitors(),
            cached_placements: BTreeMap::new(),
            manager: WindowsDesktopManager::new(None, None),
            renderer: D2dRenderer::default(),
            render,
            unboxed: crate::host_unboxed::HostUnboxedState::default(),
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
fn maximize_freeze_and_view_preserve_state_and_mark_layout_dirty() {
    let mut doc = DesktopDocument::new(4);
    let pl = BoxPlacement {
        monitor_id: "MON-2".into(),
        ..BoxPlacement::default()
    };
    let (box_id, tab_id) = doc.create_box("Work", "Main", pl).expect("create");
    let mut h = MenuTestHarness::new(doc);
    let mut hctx = h.ctx();

    dispatch_deskr_menu_cmd(box_id, CMD_ICON_LARGE, &mut hctx);
    dispatch_deskr_menu_cmd(box_id, CMD_SHOW_NAMES, &mut hctx);
    dispatch_deskr_menu_cmd(box_id, CMD_VIEW_LIST, &mut hctx);
    let tab = hctx.doc.state().boxes[0].tabs[0].view;
    assert_eq!(tab.kind, BoxViewKind::List);
    assert_eq!(tab.icon_size, IconSize::Large);
    assert!(!tab.show_names);
    assert_eq!(hctx.doc.state().boxes[0].tabs[0].id, tab_id);

    dispatch_deskr_menu_cmd(box_id, CMD_MAXIMIZE, &mut hctx);
    assert!(*hctx.layout_dirty);
    let maxed = &hctx.doc.state().default_layouts[&box_id];
    assert!(maxed.maximized);
    // 2160 px at 144 DPI = 1440 DIP; minus 16 DIP margin = 1424 DIP.
    assert!((maxed.rect_dip.width - 1424.0).abs() < 0.5);

    *hctx.layout_dirty = false;
    dispatch_deskr_menu_cmd(box_id, CMD_FREEZE, &mut hctx);
    assert!(*hctx.layout_dirty);
    assert!(hctx.doc.state().default_layouts[&box_id].frozen);
    dispatch_deskr_menu_cmd(box_id, CMD_AUTO_ROLLUP, &mut hctx);
    assert!(hctx.doc.state().boxes[0].auto_rollup);
    assert!(hctx.render.workspace_changed);
}
