//! Property-based invariant tests for `deskr-core` domain state, snapshots, and layout snapping.

use deskr_core::{
    BoxId, BoxPlacement, CleanupScope, DesktopDocument, IconSourceKey, ItemKind, ItemMetadata,
    ItemObservation, MonitorDescriptor, MonitorTopologyKey, RectDip, RectI32, SnapConfig,
    WorkspaceState, move_box, resize_box, snap_box_rect,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Op {
    AddItem(u16),
    RenameItem(u16, u16),
    MoveItem(u16, u8),
    MarkMissing(u16),
    Cleanup,
    CreateSnapshot,
    DeleteNonFirstBox(u8),
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        any::<u16>().prop_map(Op::AddItem),
        (any::<u16>(), any::<u16>()).prop_map(|(a, b)| Op::RenameItem(a, b)),
        (any::<u16>(), any::<u8>()).prop_map(|(a, b)| Op::MoveItem(a, b)),
        any::<u16>().prop_map(Op::MarkMissing),
        Just(Op::Cleanup),
        Just(Op::CreateSnapshot),
        any::<u8>().prop_map(Op::DeleteNonFirstBox),
    ]
}

fn placement_at(x: f32, y: f32, frozen: bool) -> BoxPlacement {
    BoxPlacement {
        monitor_id: "DISPLAY1".into(),
        rect_dip: RectDip {
            x,
            y,
            width: 300.0,
            height: 220.0,
        },
        z_order: 0,
        frozen,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    }
}

fn apply_op(doc: &mut DesktopDocument, op: Op, tick: u64) {
    match op {
        Op::Cleanup => {
            let _ = doc.cleanup_missing(CleanupScope::AllMissing, tick);
        }
        Op::CreateSnapshot => {
            let _ = doc.create_named_snapshot(&format!("snap_{tick}"), tick);
        }
        Op::DeleteNonFirstBox(idx) if doc.state().boxes.len() > 1 => {
            let box_idx = 1 + (usize::from(idx) % (doc.state().boxes.len() - 1));
            let box_id = doc.state().boxes[box_idx].id;
            let _ = doc.delete_box(box_id, tick);
        }
        other => apply_item_op(doc, other, tick),
    }
}

fn apply_item_op(doc: &mut DesktopDocument, op: Op, tick: u64) {
    let tabs: Vec<_> = doc
        .state()
        .boxes
        .iter()
        .flat_map(|b| b.tabs.iter().map(|t| t.id))
        .collect();
    let items: Vec<_> = doc.state().items.keys().copied().collect();
    match op {
        Op::AddItem(seed) if !tabs.is_empty() => {
            let tab_id = tabs[usize::from(seed) % tabs.len()];
            let obs = ItemObservation {
                source: IconSourceKey::FileId {
                    volume_serial: 1,
                    file_id: u128::from(seed) + u128::from(tick) * 100_000,
                },
                path: format!(r"C:\Desktop\item_{tick}_{seed}.txt"),
                display_name: format!("item_{tick}_{seed}.txt"),
                kind: ItemKind::File,
                metadata: ItemMetadata::default(),
            };
            let _ = doc.add_item(tab_id, obs, tick);
        }
        Op::RenameItem(idx, new_tag) if !items.is_empty() => {
            let id = items[usize::from(idx) % items.len()];
            if let Some(existing) = doc.state().items.get(&id).cloned() {
                let _ = doc.reconcile_item(ItemObservation {
                    source: existing.source,
                    path: format!(r"C:\Desktop\renamed_{new_tag}.txt"),
                    display_name: format!("renamed_{new_tag}.txt"),
                    kind: ItemKind::File,
                    metadata: ItemMetadata::default(),
                });
            }
        }
        Op::MoveItem(idx, tab_idx) if !items.is_empty() && tabs.len() >= 2 => {
            let id = items[usize::from(idx) % items.len()];
            let to_tab = tabs[usize::from(tab_idx) % tabs.len()];
            if let Some(from_tab) = doc
                .state()
                .boxes
                .iter()
                .flat_map(|b| b.tabs.iter())
                .find(|t| t.item_ids.contains(&id))
                .map(|t| t.id)
            {
                let _ = doc.move_item(id, from_tab, to_tab);
            }
        }
        Op::MarkMissing(idx) if !items.is_empty() => {
            let id = items[usize::from(idx) % items.len()];
            let _ = doc.mark_item_missing(id, tick);
        }
        _ => {}
    }
}

proptest! {
    #[test]
    fn random_workspace_sequences_preserve_invariants_and_snapshot_roundtrips(
        ops in prop::collection::vec(op_strategy(), 1..40)
    ) {
        let mut doc = DesktopDocument::new(8);
        let (b1, _) = doc.create_box("BoxA", "Main", placement_at(20.0, 20.0, false)).expect("b1");
        let _ = doc.create_box("BoxB", "Main", placement_at(360.0, 20.0, false));
        let _ = doc.create_box("BoxC", "Main", placement_at(700.0, 20.0, false));
        let topo = MonitorTopologyKey::from_monitors(&[MonitorDescriptor {
            stable_id: "DISPLAY1".into(),
            bounds_px: RectI32 { x: 0, y: 0, width: 1920, height: 1080 },
            work_area_px: RectI32 { x: 0, y: 0, width: 1920, height: 1032 },
            dpi: 96,
            is_primary: true,
        }]);
        doc.set_box_placement(Some(&topo), b1, placement_at(48.0, 48.0, false)).expect("topo");
        let baseline_id = doc.create_named_snapshot("baseline", 1).expect("baseline");
        let baseline_state = doc.state().clone();

        for (step, op) in ops.into_iter().enumerate() {
            apply_op(&mut doc, op, (step as u64) + 10);
            prop_assert!(doc.state().validate_invariants().is_ok());
        }

        let json = serde_json::to_vec(doc.state()).expect("serialize state");
        let round_trip: WorkspaceState = serde_json::from_slice(&json).expect("deserialize state");
        prop_assert_eq!(&round_trip, doc.state());

        doc.restore_snapshot(baseline_id, 9_999).expect("restore baseline");
        prop_assert_eq!(doc.state(), &baseline_state);
        prop_assert!(doc.state().validate_invariants().is_ok());
    }

    #[test]
    fn snap_box_rect_is_always_bounded_and_frozen_boxes_never_move(
        x in -500.0f32..2500.0f32,
        y in -500.0f32..1600.0f32,
        w in 0.0f32..2500.0f32,
        h in 0.0f32..1600.0f32,
    ) {
        let area = RectDip { x: 0.0, y: 0.0, width: 1920.0, height: 1032.0 };
        let cfg = SnapConfig::default();
        let peer = RectDip { x: 100.0, y: 100.0, width: 320.0, height: 240.0 };
        let snapped = snap_box_rect(RectDip { x, y, width: w, height: h }, area, &[peer], &cfg);
        prop_assert!(snapped.is_finite_non_neg());
        prop_assert!(snapped.x >= area.x);
        prop_assert!(snapped.y >= area.y);
        prop_assert!(snapped.right() <= area.right() + 0.001);
        prop_assert!(snapped.bottom() <= area.bottom() + 0.001);
        prop_assert!(snapped.width >= cfg.min_width_dip);
        prop_assert!(snapped.height >= cfg.min_height_dip);

        let mut frozen = placement_at(120.0, 140.0, true);
        let original = frozen.rect_dip;
        let candidate = RectDip { x, y, width: w, height: h };
        prop_assert!(move_box(BoxId(7), &mut frozen, (x, y), area, &[peer], &cfg).is_err());
        prop_assert_eq!(frozen.rect_dip, original);
        prop_assert!(resize_box(BoxId(7), &mut frozen, candidate, area, &[peer], &cfg).is_err());
        prop_assert_eq!(frozen.rect_dip, original);
    }

    #[test]
    fn monitor_topology_key_is_permutation_invariant(
        dpi_a in 96u32..240u32,
        dpi_b in 96u32..240u32,
    ) {
        let a = MonitorDescriptor {
            stable_id: "MON-A".into(),
            bounds_px: RectI32 { x: 0, y: 0, width: 1920, height: 1080 },
            work_area_px: RectI32 { x: 0, y: 0, width: 1920, height: 1032 },
            dpi: dpi_a,
            is_primary: true,
        };
        let b = MonitorDescriptor {
            stable_id: "MON-B".into(),
            bounds_px: RectI32 { x: 1920, y: 0, width: 2560, height: 1440 },
            work_area_px: RectI32 { x: 1920, y: 0, width: 2560, height: 1392 },
            dpi: dpi_b,
            is_primary: false,
        };
        prop_assert_eq!(
            MonitorTopologyKey::from_monitors(&[a.clone(), b.clone()]),
            MonitorTopologyKey::from_monitors(&[b, a])
        );
    }
}
