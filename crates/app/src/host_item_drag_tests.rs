use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use deskr_core::{
    BoxPlacement, Config, DesktopDocument, FileObjectId, IconSourceKey, ItemKind, ItemMetadata,
    ItemObservation, MonitorDescriptor, MotionConfig, RectI32, ShellItemIdentity,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::unboxed_grid::{
    DesktopGridSpec, layout_unboxed_entries_with_saved, lookup_saved_position,
};
use deskr_features::unboxed_items::UnboxedDesktopEntry;
use deskr_platform::{DropEffect, DropTargetHit};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;

use super::*;
use crate::host_dnd::{ActiveInternalDrag, HostDndCoordinator, PendingDndOp};
use crate::host_dnd_ops::drain_and_apply_dnd_ops;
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

impl DragTestEnv {
    fn push_and_drain(
        &mut self,
        op: PendingDndOp,
        ts: u64,
    ) -> crate::host_dnd_ops::DndDrainSummary {
        self.dnd.shared.borrow_mut().pending_ops.push_back(op);
        drain_and_apply_dnd_ops(
            &self.dnd,
            &mut self.doc,
            &mut self.render,
            &mut self.unboxed,
            &self.manager,
            &self.monitors,
            None,
            ts,
        )
    }
}

fn box_insert_op(
    box_id: BoxId,
    tab_id: TabId,
    insert_index: Option<usize>,
    source_box: BoxId,
    source_tab: TabId,
    item_ids: Vec<ItemId>,
) -> PendingDndOp {
    PendingDndOp::DropOnBox {
        box_id,
        hit: DropTargetHit::BoxInsertion {
            box_id,
            tab_id,
            insert_index,
            preferred_effect: DropEffect::Copy,
            is_virtual_box: true,
        },
        paths: vec![],
        effect: DropEffect::Copy,
        internal: Some(ActiveInternalDrag::BoxItems {
            source_box,
            source_tab,
            source_is_manual: true,
            item_ids,
            paths: vec![],
        }),
    }
}

#[test]
fn multi_item_box_to_desktop_drop_removes_all_and_places_in_non_overlapping_grid_slots() {
    let mut doc = DesktopDocument::new(4);
    let (b1, t1) = doc
        .create_box("Box 1", "Main", BoxPlacement::default())
        .expect("b1");
    let i1 = doc.add_item(t1, sample_obs(701, "A.png"), 100).expect("i1");
    let i2 = doc.add_item(t1, sample_obs(702, "B.png"), 100).expect("i2");
    let i3 = doc.add_item(t1, sample_obs(703, "C.png"), 100).expect("i3");
    let paths: Vec<PathBuf> = ["A.png", "B.png", "C.png"]
        .iter()
        .map(|n| PathBuf::from(format!(r"C:\Users\u\Desktop\{n}")))
        .collect();
    let mut env = DragTestEnv::new(doc);
    let sum = env.push_and_drain(
        PendingDndOp::DropOnDesktop {
            drop_screen_px: (740, 460),
            paths: paths.clone(),
            effect: DropEffect::Move,
            internal: Some(ActiveInternalDrag::BoxItems {
                source_box: b1,
                source_tab: t1,
                source_is_manual: true,
                item_ids: vec![i1, i2, i3],
                paths,
            }),
        },
        200,
    );
    assert!(sum.doc_changed && sum.positions_changed);
    assert!(env.doc.state().boxes[0].tabs[0].item_ids.is_empty());
    assert!(env.doc.state().items.is_empty());

    let work = env.monitors[0].work_area_px;
    let grid = DesktopGridSpec::for_work_area(work, 96);
    let (base_c, base_r) = grid.cursor_px_to_cell(740, 460);
    let entries = [
        sample_unboxed_entry(701, "A.png"),
        sample_unboxed_entry(702, "B.png"),
        sample_unboxed_entry(703, "C.png"),
    ];
    let placed =
        layout_unboxed_entries_with_saved(&entries, env.unboxed.saved_positions(), work, 96);
    assert_eq!(placed[0].1, grid.cell_rect(base_c, base_r));
    assert_ne!(placed[0].1, placed[1].1);
    assert_ne!(placed[1].1, placed[2].1);
    assert_ne!(placed[0].1, placed[2].1);
}

#[test]
fn multi_item_box_to_box_and_tab_ole_drop_moves_all_atomically_and_reorders() {
    let mut doc = DesktopDocument::new(4);
    let (b1, t1) = doc
        .create_box("One", "Main", BoxPlacement::default())
        .expect("b1");
    let (b2, _t2) = doc
        .create_box("Two", "Main", BoxPlacement::default())
        .expect("b2");
    let t2_alt = doc.add_tab(b2, "Work", TabSource::Manual).expect("tab2");
    let i1 = doc.add_item(t1, sample_obs(801, "1.txt"), 100).expect("1");
    let i2 = doc.add_item(t1, sample_obs(802, "2.txt"), 100).expect("2");
    let i3 = doc.add_item(t1, sample_obs(803, "3.txt"), 100).expect("3");
    let mut env = DragTestEnv::new(doc);
    env.render.interactions.entry(b1).or_default().selected = [i1, i2, i3].into_iter().collect();

    // Move all 3 directly onto Box 2's inactive tab pill (`t2_alt`).
    let sum = env.push_and_drain(
        box_insert_op(b2, t2_alt, None, b1, t1, vec![i1, i2, i3]),
        200,
    );
    assert!(sum.doc_changed);
    assert!(env.doc.state().boxes[0].tabs[0].item_ids.is_empty());
    assert!(env.render.interactions[&b1].selected.is_empty());
    assert_eq!(env.doc.state().boxes[1].tabs[1].item_ids, vec![i1, i2, i3]);
    assert_eq!(env.doc.state().boxes[1].active_tab, t2_alt);

    // Reorder [i2, i3] to front inside the same tab preserving both items.
    let sum2 = env.push_and_drain(
        box_insert_op(b2, t2_alt, Some(0), b2, t2_alt, vec![i2, i3]),
        201,
    );
    assert!(sum2.doc_changed);
    assert_eq!(env.doc.state().boxes[1].tabs[1].item_ids, vec![i2, i3, i1]);
}

#[test]
fn return_to_desktop_menu_restores_remembered_slot_without_shifting_other_icons() {
    use deskr_core::JournaledDesktopItem;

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
        assert!(return_items_to_desktop(b1, t1, &[item_id], None, &mut hctx));
    }
    assert!(env.doc.state().boxes[0].tabs[0].item_ids.is_empty());
    assert_eq!(
        lookup_saved_position(env.unboxed.saved_positions(), &remembered),
        Some((166, 202))
    );
}

#[test]
fn dropping_into_box_marks_only_target_box_dirty_leaving_sibling_untouched() {
    let mut doc = DesktopDocument::new(4);
    let (b1, t1) = doc
        .create_box("Upper", "Main", BoxPlacement::default())
        .expect("b1");
    let (b2, _t2) = doc
        .create_box("Lower", "Main", BoxPlacement::default())
        .expect("b2");
    let i1 = doc
        .add_item(t1, sample_obs(901, "Alpha.txt"), 100)
        .expect("i1");
    let i2 = doc
        .add_item(t1, sample_obs(902, "Beta.txt"), 100)
        .expect("i2");
    let mut env = DragTestEnv::new(doc);
    let fp_b2_before = crate::host_adapter::box_content_fingerprint(
        &env.doc.state().boxes[1],
        &env.doc.state().items,
        env.doc.state().default_layouts.get(&b2),
    );
    env.render.dirty_all = false;
    env.render.dirty_boxes.clear();

    // Reorder inside b1: only b1 is reported dirty; untouched empty b2 stays clean.
    let sum = env.push_and_drain(box_insert_op(b1, t1, Some(0), b1, t1, vec![i2]), 210);
    assert!(sum.doc_changed);
    assert_eq!(sum.dirty_boxes, vec![b1]);
    let fp_b2_after = crate::host_adapter::box_content_fingerprint(
        &env.doc.state().boxes[1],
        &env.doc.state().items,
        env.doc.state().default_layouts.get(&b2),
    );
    assert_eq!(fp_b2_before, fp_b2_after);

    // Icon drain for overlay + Box 1 must mark ONLY Box 1 dirty (never empty Box 2).
    let overlay_src = IconSourceKey::FileId {
        volume_serial: 1,
        file_id: 5555,
    };
    let box1_src = env.doc.state().items[&i1].source.clone();
    env.render
        .mark_boxes_matching_icon_sources(&env.doc, &[overlay_src, box1_src]);
    assert!(!env.render.dirty_all);
    assert!(env.render.dirty_boxes.contains(&b1));
    assert!(!env.render.dirty_boxes.contains(&b2));
}

#[test]
fn active_topology_key_matches_same_stable_id_fallback() {
    use deskr_core::MonitorTopologyKey;

    let mut doc = DesktopDocument::new(4);
    let (b1, _) = doc
        .create_box("One", "Main", BoxPlacement::default())
        .expect("b1");
    let orig = MonitorDescriptor {
        stable_id: "MON-1".into(),
        bounds_px: RectI32::new(0, 0, 1920, 1080),
        work_area_px: RectI32::new(0, 0, 1920, 1032),
        dpi: 96,
        is_primary: true,
    };
    let orig_key = MonitorTopologyKey::from_monitors(std::slice::from_ref(&orig));
    doc.set_box_placement(Some(&orig_key), b1, BoxPlacement::default())
        .expect("set");
    let tweaked = MonitorDescriptor {
        work_area_px: RectI32::new(0, 0, 1920, 1040),
        ..orig
    };
    let resolved = crate::host_input_actions::active_topology_key(doc.state(), &[tweaked]);
    assert_eq!(resolved, Some(orig_key));
}
