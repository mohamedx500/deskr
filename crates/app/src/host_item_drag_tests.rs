use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use deskr_core::{
    BoxPlacement, Config, DesktopDocument, FileObjectId, IconSourceKey, ItemKind, ItemMetadata,
    ItemObservation, MonitorDescriptor, MotionConfig, RectDip, RectI32, ShellItemIdentity,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::unboxed_grid::{DesktopGridSpec, layout_unboxed_entries_with_saved};
use deskr_features::unboxed_items::UnboxedDesktopEntry;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;

use super::*;
use crate::host_dnd::HostDndCoordinator;
use crate::host_render::HostRenderState;
use crate::host_unboxed::HostUnboxedState;

struct DragTestEnv {
    doc: DesktopDocument,
    config: Config,
    motion: MotionConfig,
    persistence: DebouncedPersistence,
    boxes_visible: bool,
    layout_dirty: bool,
    shutdown: bool,
    restore: bool,
    monitors: Vec<MonitorDescriptor>,
    cached: BTreeMap<BoxId, BoxPlacement>,
    manager: WindowsDesktopManager,
    renderer: D2dRenderer,
    render: HostRenderState,
    unboxed: HostUnboxedState,
    dnd: HostDndCoordinator,
}

impl DragTestEnv {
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
            monitors: vec![MonitorDescriptor {
                stable_id: "MON-1".into(),
                bounds_px: RectI32::new(0, 0, 1920, 1080),
                work_area_px: RectI32::new(0, 0, 1920, 1032),
                dpi: 96,
                is_primary: true,
            }],
            cached: BTreeMap::new(),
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
            cached_placements: &mut self.cached,
            manager: &self.manager,
            renderer: &mut self.renderer,
            render: &mut self.render,
            unboxed: &mut self.unboxed,
            dnd: &mut self.dnd,
            tray: None,
            now_mono: Duration::from_secs(2),
            now_epoch_secs: 200,
        }
    }
}

fn sample_obs(file_id: u128, name: &str) -> ItemObservation {
    ItemObservation {
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id,
        },
        path: format!(r"C:\Users\u\Desktop\{name}"),
        display_name: name.to_owned(),
        kind: ItemKind::File,
        metadata: ItemMetadata::default(),
    }
}

fn sample_unboxed_entry(file_id: u128, name: &str) -> UnboxedDesktopEntry {
    let path = format!(r"C:\Users\u\Desktop\{name}");
    UnboxedDesktopEntry {
        identity: ShellItemIdentity::filesystem(
            Some(FileObjectId {
                volume_serial: 1,
                file_id_128: file_id,
            }),
            &path,
            false,
        ),
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id,
        },
        path: PathBuf::from(path),
        display_name: name.into(),
        original_pos_px: None,
        content_stamp: None,
    }
}

#[test]
fn box_to_desktop_drag_out_removes_item_and_snaps_to_drop_coordinates() {
    let mut doc = DesktopDocument::new(4);
    let (b1, t1) = doc
        .create_box(
            "Box 1",
            "Main",
            BoxPlacement {
                rect_dip: RectDip::new(40.0, 40.0, 260.0, 200.0),
                ..BoxPlacement::default()
            },
        )
        .expect("b1");
    let item_id = doc
        .add_item(t1, sample_obs(777, "GL.png"), 100)
        .expect("add");
    let mut env = DragTestEnv::new(doc);
    {
        let mut hctx = env.ctx();
        begin_box_item_drag(b1, vec![item_id], &mut hctx);
        assert!(hctx.render.active_item_drag.is_some());
        assert!(step_box_item_drag(
            b1,
            700.0,
            420.0,
            Some((740, 460)),
            &mut hctx
        ));
        assert!(finish_box_item_drag(
            b1,
            700.0,
            420.0,
            Some((740, 460)),
            &mut hctx
        ));
    }
    assert!(env.doc.state().boxes[0].tabs[0].item_ids.is_empty());
    assert!(env.doc.state().items.is_empty());
    assert!(env.layout_dirty && env.persistence.is_dirty());

    let work = env.monitors[0].work_area_px;
    let grid = DesktopGridSpec::for_work_area(work, 96);
    let (col, row) = grid.cursor_px_to_cell(740, 460);
    let entry = sample_unboxed_entry(777, "GL.png");
    let placed =
        layout_unboxed_entries_with_saved(&[entry], env.unboxed.saved_positions(), work, 96);
    assert_eq!(placed[0].1, grid.cell_rect(col, row));
}

#[test]
fn box_to_box_drag_moves_item_between_manual_tabs() {
    let mut doc = DesktopDocument::new(4);
    let (b1, t1) = doc
        .create_box(
            "One",
            "Main",
            BoxPlacement {
                rect_dip: RectDip::new(40.0, 40.0, 260.0, 200.0),
                ..BoxPlacement::default()
            },
        )
        .expect("b1");
    let (_b2, _t2) = doc
        .create_box(
            "Two",
            "Main",
            BoxPlacement {
                rect_dip: RectDip::new(500.0, 40.0, 260.0, 200.0),
                ..BoxPlacement::default()
            },
        )
        .expect("b2");
    let item_id = doc
        .add_item(t1, sample_obs(888, "notes.txt"), 100)
        .expect("add");
    let mut env = DragTestEnv::new(doc);
    {
        let mut hctx = env.ctx();
        begin_box_item_drag(b1, vec![item_id], &mut hctx);
        assert!(finish_box_item_drag(
            b1,
            560.0,
            120.0,
            Some((600, 120)),
            &mut hctx
        ));
    }
    assert!(env.doc.state().boxes[0].tabs[0].item_ids.is_empty());
    assert_eq!(env.doc.state().boxes[1].tabs[0].item_ids, vec![item_id]);
}

#[test]
fn return_to_desktop_menu_restores_remembered_slot_without_shifting_other_icons() {
    use deskr_core::JournaledDesktopItem;
    use deskr_features::unboxed_grid::lookup_saved_position;

    let mut doc = DesktopDocument::new(4);
    let (b1, t1) = doc
        .create_box("One", "Main", BoxPlacement::default())
        .expect("b1");
    let item_id = doc
        .add_item(t1, sample_obs(999, "Restored.txt"), 100)
        .expect("add");
    let remembered = ShellItemIdentity::filesystem(
        Some(FileObjectId {
            volume_serial: 1,
            file_id_128: 999,
        }),
        r"C:\Users\u\Desktop\Restored.txt",
        false,
    );
    let mut env = DragTestEnv::new(doc);
    env.unboxed = HostUnboxedState::with_initial_state(
        BTreeMap::new(),
        vec![JournaledDesktopItem {
            identity: remembered.clone(),
            display_name: "Restored.txt".into(),
            original_pos_px: Some((166, 202)),
            monitor_id: Some("MON-1".into()),
            dpi: 96,
            hidden_in_box: None,
        }],
    );
    {
        let mut hctx = env.ctx();
        // Context-menu Return to Desktop passes drop_screen_px = None.
        assert!(return_items_to_desktop(b1, t1, &[item_id], None, &mut hctx));
    }
    assert!(env.doc.state().boxes[0].tabs[0].item_ids.is_empty());
    assert_eq!(
        lookup_saved_position(env.unboxed.saved_positions(), &remembered),
        Some((166, 202))
    );
}
