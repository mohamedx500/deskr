use super::*;
use crate::items::{ItemAvailability, ItemKind, ItemMetadata, ItemObservation};
use crate::layout::RectDip;
use crate::model::IconSourceKey;

fn default_placement() -> BoxPlacement {
    BoxPlacement {
        monitor_id: "DISPLAY1".into(),
        rect_dip: RectDip {
            x: 32.0,
            y: 32.0,
            width: 320.0,
            height: 240.0,
        },
        z_order: 0,
        frozen: false,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    }
}

fn obs(name: &str, file_id: u128) -> ItemObservation {
    ItemObservation {
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id,
        },
        path: format!(r"C:\Desktop\{name}"),
        display_name: name.to_owned(),
        kind: ItemKind::File,
        metadata: ItemMetadata::default(),
    }
}

#[test]
fn destructive_actions_record_auto_snapshots_and_restore_deterministically() {
    let mut doc = DesktopDocument::new(2);
    let (b1, t1) = doc
        .create_box("Work", "Main", default_placement())
        .expect("create b1");
    let (b2, t2) = doc
        .create_box("Media", "Pictures", default_placement())
        .expect("create b2");
    let i1 = doc.add_item(t1, obs("a.txt", 11), 100).expect("add i1");
    let i2 = doc.add_item(t2, obs("b.png", 22), 100).expect("add i2");
    assert!(doc.state().validate_invariants().is_ok());

    let named = doc.create_named_snapshot("baseline", 200).expect("named");
    let saved_state = doc.state().clone();

    assert!(doc.mark_item_missing(i1, 300).is_ok());
    let (_, cleaned) = doc
        .cleanup_missing(CleanupScope::AllMissing, 400)
        .expect("cleanup");
    assert_eq!(cleaned, 1);
    assert!(!doc.state().items.contains_key(&i1));

    assert!(doc.delete_box(b2, 500).is_ok());
    assert!(!doc.state().items.contains_key(&i2));
    assert_eq!(doc.state().boxes.len(), 1);
    assert_eq!(doc.state().boxes[0].id, b1);

    doc.restore_snapshot(named, 600).expect("restore");
    assert_eq!(doc.state(), &saved_state);
    assert!(doc.state().validate_invariants().is_ok());

    // Named snapshot is preserved while auto-snapshots respect FIFO cap of 2.
    let named_count = doc
        .snapshots()
        .iter()
        .filter(|s| matches!(s.kind, SnapshotKind::Named { .. }))
        .count();
    let auto_count = doc
        .snapshots()
        .iter()
        .filter(|s| matches!(s.kind, SnapshotKind::AutoBeforeDestructive { .. }))
        .count();
    assert_eq!(named_count, 1);
    assert_eq!(auto_count, 2);
}

#[test]
fn validate_invariants_rejects_orphaned_items_and_bad_schema_version() {
    let mut state = WorkspaceState {
        schema_version: 99,
        ..WorkspaceState::default()
    };
    assert!(matches!(
        state.validate_invariants(),
        Err(CoreError::UnsupportedSchemaVersion {
            kind: "workspace",
            found: 99,
            expected: 1
        })
    ));

    state.schema_version = WORKSPACE_SCHEMA_VERSION;
    state.next_item_id = 5;
    state.items.insert(
        ItemId(1),
        ItemRef {
            id: ItemId(1),
            source: IconSourceKey::Path("orphan".into()),
            path: "orphan".into(),
            display_name: "orphan".into(),
            kind: ItemKind::File,
            availability: ItemAvailability::Available,
            metadata: ItemMetadata::default(),
            manual_order: 0,
        },
    );
    assert!(matches!(
        state.validate_invariants(),
        Err(CoreError::Validation { field: "items", .. })
    ));
}

#[test]
fn reset_rules_deduplicates_items_already_owned_by_manual_tabs() {
    let mut doc = DesktopDocument::new(8);
    let (b1, t1_manual) = doc
        .create_box("Work", "Manual1", default_placement())
        .expect("b1");
    let t2_rule = doc
        .add_tab(
            b1,
            "RuleA",
            TabSource::RuleBased {
                rules: Vec::new(),
                match_all: true,
            },
        )
        .expect("t2");
    let t3_rule = doc
        .add_tab(
            b1,
            "RuleB",
            TabSource::RuleBased {
                rules: Vec::new(),
                match_all: false,
            },
        )
        .expect("t3");

    let shared_id = doc
        .add_item(t1_manual, obs("shared.txt", 101), 10)
        .expect("shared manual");
    assert_eq!(
        doc.add_item(t2_rule, obs("shared.txt", 101), 11)
            .expect("shared ruleA"),
        shared_id
    );
    let rule_only_id = doc
        .add_item(t2_rule, obs("rule_only.txt", 102), 12)
        .expect("rule only");
    assert_eq!(
        doc.add_item(t3_rule, obs("rule_only.txt", 102), 13)
            .expect("ruleB dup"),
        rule_only_id
    );

    let snap = doc.reset_rules(b1, 50).expect("reset_rules");
    assert!(doc.state().validate_invariants().is_ok());
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![shared_id]);
    assert_eq!(doc.state().boxes[0].tabs[1].item_ids, vec![rule_only_id]);
    assert!(doc.state().boxes[0].tabs[2].item_ids.is_empty());

    doc.restore_snapshot(snap, 60).expect("restore");
    assert!(matches!(
        doc.state().boxes[0].tabs[1].source,
        TabSource::RuleBased { .. }
    ));
}

#[test]
fn add_item_reconciled_handles_non_manual_and_rejects_second_manual_tab() {
    let mut doc = DesktopDocument::new(8);
    let (b1, t1_manual) = doc
        .create_box("Work", "Manual1", default_placement())
        .expect("b1");
    let t2_manual = doc.add_tab(b1, "Manual2", TabSource::Manual).expect("t2");
    let t3_portal = doc
        .add_tab(
            b1,
            "Portal",
            TabSource::FolderPortal {
                root_path: r"C:\Desktop".into(),
                recursive: false,
                include_globs: Vec::new(),
                exclude_globs: Vec::new(),
            },
        )
        .expect("t3");

    let item_id = doc
        .add_item(t1_manual, obs("a.txt", 55), 10)
        .expect("add to manual1");
    assert_eq!(
        doc.add_item(t3_portal, obs("a.txt", 55), 11)
            .expect("add to portal"),
        item_id
    );
    assert_eq!(doc.state().boxes[0].tabs[2].item_ids, vec![item_id]);

    let err = doc
        .add_item(t2_manual, obs("a.txt", 55), 12)
        .expect_err("reject second manual tab");
    assert!(matches!(
        err,
        CoreError::Validation {
            field: "tab.item_ids",
            ..
        }
    ));
    assert!(doc.state().boxes[0].tabs[1].item_ids.is_empty());
    assert!(doc.state().validate_invariants().is_ok());
}

#[test]
fn cleanup_missing_unknown_scope_errors_and_opacity_bounds_validate() {
    let mut doc = DesktopDocument::new(4);
    assert!(matches!(
        doc.cleanup_missing(CleanupScope::Box(BoxId(999)), 10),
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        doc.cleanup_missing(CleanupScope::Tab(TabId(999)), 10),
        Err(CoreError::NotFound(_))
    ));
    assert!(doc.snapshots().is_empty());

    let _ = doc
        .create_box("Work", "Main", default_placement())
        .expect("box");
    let mut bad_state = doc.state().clone();
    bad_state.boxes[0].opacity = f32::NAN;
    assert!(matches!(
        bad_state.validate_invariants(),
        Err(CoreError::Validation {
            field: "box.opacity",
            ..
        })
    ));
    bad_state.boxes[0].opacity = 0.8;
    bad_state.boxes[0].away_opacity = 1.2;
    assert!(matches!(
        bad_state.validate_invariants(),
        Err(CoreError::Validation {
            field: "box.opacity",
            ..
        })
    ));
}

#[test]
fn legacy_desktop_box_json_without_new_appearance_fields_deserializes() {
    let mut doc = DesktopDocument::new(2);
    let _ = doc
        .create_box("Legacy", "Main", default_placement())
        .expect("box");
    let mut val = serde_json::to_value(doc.state()).expect("to_value");
    let obj = val["boxes"][0].as_object_mut().expect("box obj");
    obj.remove("color_rgb");
    obj.remove("title_font_family");
    obj.remove("title_font_size_dip");
    let decoded: WorkspaceState = serde_json::from_value(val).expect("deserialize legacy");
    assert_eq!(decoded.schema_version, WORKSPACE_SCHEMA_VERSION);
    assert_eq!(decoded.boxes[0].color_rgb, None);
    assert_eq!(decoded.boxes[0].title_font_family, None);
    assert_eq!(decoded.boxes[0].title_font_size_dip, None);
    assert!(decoded.validate_invariants().is_ok());
}
