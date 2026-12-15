use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use deskr_core::{
    BoxPlacement, DesktopDocument, FileObjectId, IconSourceKey, MonitorDescriptor, RectDip,
    RectI32, ShellItemIdentity,
};
use deskr_features::store::RedbStore;
use deskr_features::unboxed_grid::{
    DesktopGridSpec, layout_unboxed_entries_with_saved, reconcile_unboxed_layout,
    stable_identity_key,
};
use deskr_features::unboxed_items::UnboxedDesktopEntry;
use deskr_ui_kit::Rect;

use super::*;

fn mk_entry(id: u128, name: &str, orig_pos: Option<(i32, i32)>) -> UnboxedDesktopEntry {
    let path = format!(r"C:\Users\u\Desktop\{name}");
    UnboxedDesktopEntry {
        identity: ShellItemIdentity::filesystem(
            Some(FileObjectId {
                volume_serial: 1,
                file_id_128: id,
            }),
            &path,
            false,
        ),
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id: id,
        },
        path: PathBuf::from(path),
        display_name: name.to_owned(),
        original_pos_px: orig_pos,
        content_stamp: None,
    }
}

#[test]
fn marquee_rect_selects_multiple_icons_and_ctrl_toggles_cleanly() {
    let work = RectI32::new(0, 0, 1920, 1032);
    let grid = DesktopGridSpec::for_work_area(work, 96);
    let entries = vec![
        mk_entry(1, "A.txt", Some((14, 2))),
        mk_entry(2, "B.txt", Some((14, 102))),
        mk_entry(3, "C.txt", Some((90, 2))),
        mk_entry(4, "D.txt", Some((394, 402))),
    ];
    let mut saved = BTreeMap::new();
    let (placed, _) = reconcile_unboxed_layout(&entries, &mut saved, &grid);
    let rects_dip: Vec<Rect> = placed.iter().map(|(_, r)| rect_px_to_dip(*r, 96)).collect();

    // Plain marquee over A, B, and C (excludes distant D).
    let marquee = Rect::new(5.0, 0.0, 120.0, 140.0);
    let sel = apply_marquee_selection(
        marquee,
        &entries,
        &rects_dip,
        &BTreeSet::new(),
        false,
        false,
    );
    assert_eq!(sel.len(), 3);
    assert!(sel.contains(&stable_identity_key(&entries[0].identity)));
    assert!(sel.contains(&stable_identity_key(&entries[1].identity)));
    assert!(sel.contains(&stable_identity_key(&entries[2].identity)));
    assert!(!sel.contains(&stable_identity_key(&entries[3].identity)));

    // Ctrl+Marquee over A and D toggles A off and D on while keeping B and C selected.
    let ctrl_box = Rect::new(10.0, 0.0, 20.0, 20.0);
    let toggled = apply_marquee_selection(ctrl_box, &entries, &rects_dip, &sel, true, false);
    assert_eq!(toggled.len(), 2);
    assert!(!toggled.contains(&stable_identity_key(&entries[0].identity)));
    assert!(toggled.contains(&stable_identity_key(&entries[1].identity)));
    assert!(toggled.contains(&stable_identity_key(&entries[2].identity)));
}

#[test]
fn multi_icon_drag_into_box_moves_all_selected_and_preserves_remaining_anchors() {
    let work = RectI32::new(0, 0, 1920, 1032);
    let grid = DesktopGridSpec::for_work_area(work, 96);
    let entries = vec![
        mk_entry(10, "A.txt", Some((14, 2))),
        mk_entry(20, "B.txt", Some((14, 102))),
        mk_entry(30, "C.txt", Some((90, 2))),
        mk_entry(40, "D.txt", Some((166, 202))),
    ];
    let mut saved = BTreeMap::new();
    let (placed0, _) = reconcile_unboxed_layout(&entries, &mut saved, &grid);
    let rects_px: Vec<RectI32> = placed0.iter().map(|(_, r)| *r).collect();
    let rects_dip: Vec<Rect> = rects_px.iter().map(|r| rect_px_to_dip(*r, 96)).collect();

    let mut doc = DesktopDocument::new(4);
    let (box_id, _) = doc
        .create_box("Work", "Main", BoxPlacement::default())
        .expect("box");
    let drag = UnboxedDragState::pending_multi(
        0,
        &[0, 1, 2],
        &entries,
        &rects_px,
        30.0,
        30.0,
        Some((30, 30)),
        rects_dip[0],
        &grid,
        false,
    );
    let moved = add_unboxed_entries_to_box(&drag.items, &entries, box_id, &mut doc, 100);
    assert_eq!(moved.len(), 3);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids.len(), 3);

    // Remaining icon D stays at its exact original anchor (166, 202), zero reflow.
    let remaining = vec![entries[3].clone()];
    let (placed1, _) = reconcile_unboxed_layout(&remaining, &mut saved, &grid);
    assert_eq!(placed1[0].1, grid.cell_rect(2, 2));
    assert_eq!(grid.icon_rect(2, 2).x, 166);
    assert_eq!(grid.cell_screen_origin(2, 2), (166, 202));
}

#[test]
fn multi_icon_drag_to_desktop_preserves_relative_offsets_without_moving_unselected() {
    let work = RectI32::new(0, 0, 1920, 1032);
    let grid = DesktopGridSpec::for_work_area(work, 96);
    let entries = vec![
        mk_entry(1, "A.txt", Some((14, 2))),       // (0, 0)
        mk_entry(2, "B.txt", Some((14, 102))),     // (0, 1) -> rel (0, +1)
        mk_entry(3, "C.txt", Some((90, 2))),       // (1, 0) -> rel (+1, 0)
        mk_entry(4, "Keep.txt", Some((394, 302))), // (5, 3) unselected anchor!
    ];
    let mut saved = BTreeMap::new();
    let (placed0, _) = reconcile_unboxed_layout(&entries, &mut saved, &grid);
    let mut rects_px: Vec<RectI32> = placed0.iter().map(|(_, r)| *r).collect();
    let mut rects_dip: Vec<Rect> = rects_px.iter().map(|r| rect_px_to_dip(*r, 96)).collect();

    let drag = UnboxedDragState::pending_multi(
        0,
        &[0, 1, 2],
        &entries,
        &rects_px,
        30.0,
        30.0,
        Some((30, 30)),
        rects_dip[0],
        &grid,
        false,
    );
    // Drop anchor at col 10, row 2 -> (14 + 10*76 + 10, 2 + 2*100 + 10) = (784, 212).
    assert!(reposition_unboxed_entries_at_drop(
        &drag.items,
        &mut rects_px,
        &mut rects_dip,
        &mut saved,
        (784, 212),
        &grid,
    ));
    assert_eq!(rects_px[0], grid.cell_rect(10, 2));
    assert_eq!(rects_px[1], grid.cell_rect(10, 3));
    assert_eq!(rects_px[2], grid.cell_rect(11, 2));
    // Unselected icon Keep.txt did NOT move at all.
    assert_eq!(rects_px[3], grid.cell_rect(5, 3));
    for i in 0..rects_px.len() {
        for j in (i + 1)..rects_px.len() {
            assert_ne!(rects_px[i], rects_px[j]);
        }
    }
}

#[test]
fn unboxed_drag_reposition_snaps_and_persists_across_redb_restart() {
    let work = RectI32::new(0, 0, 1920, 1032);
    let entries = vec![
        mk_entry(10, "Alpha.txt", None),
        mk_entry(20, "Beta.txt", None),
    ];
    let mut saved = BTreeMap::new();
    let grid = DesktopGridSpec::for_work_area(work, 96);
    let (placed, _) = reconcile_unboxed_layout(&entries, &mut saved, &grid);
    let mut rects_px: Vec<RectI32> = placed.iter().map(|(_, r)| *r).collect();
    let mut rects_dip: Vec<Rect> = rects_px.iter().map(|r| rect_px_to_dip(*r, 96)).collect();

    let drag = UnboxedDragState::pending_multi(
        0,
        &[0],
        &entries,
        &rects_px,
        20.0,
        20.0,
        Some((20, 20)),
        rects_dip[0],
        &grid,
        false,
    );
    assert!(reposition_unboxed_entries_at_drop(
        &drag.items,
        &mut rects_px,
        &mut rects_dip,
        &mut saved,
        (420, 340),
        &grid,
    ));
    let expected_rect = rects_px[0];
    assert!(expected_rect.x >= 350 && expected_rect.y >= 280);

    let dir = std::env::temp_dir().join(format!("deskr_unboxed_drag_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db_path = dir.join("deskr.redb");
    {
        let store = RedbStore::open_or_create(&db_path).expect("open store");
        store
            .save_unboxed_positions(&saved)
            .expect("save positions");
    }
    let reloaded = RedbStore::open_or_create(&db_path)
        .expect("reopen store")
        .load_unboxed_positions()
        .expect("load positions");
    let after_restart = layout_unboxed_entries_with_saved(&entries, &reloaded, work, 96);
    assert_eq!(after_restart[0].1, expected_rect);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolve_box_at_screen_px_hits_topmost_visible_box_and_misses_empty_desktop() {
    let mut doc = DesktopDocument::new(4);
    let (b1, _) = doc
        .create_box(
            "One",
            "Main",
            BoxPlacement {
                rect_dip: RectDip::new(100.0, 100.0, 300.0, 220.0),
                ..BoxPlacement::default()
            },
        )
        .expect("b1");
    let mon = vec![MonitorDescriptor {
        stable_id: "MON-1".into(),
        bounds_px: RectI32::new(0, 0, 1920, 1080),
        work_area_px: RectI32::new(0, 0, 1920, 1032),
        dpi: 96,
        is_primary: true,
    }];
    let empty = BTreeMap::new();
    assert_eq!(
        resolve_box_at_screen_px((200, 200), &doc, &empty, &mon, true),
        Some(b1)
    );
    assert_eq!(
        resolve_box_at_screen_px((900, 600), &doc, &empty, &mon, true),
        None
    );
    assert_eq!(
        resolve_box_at_screen_px((200, 200), &doc, &empty, &mon, false),
        None
    );
}

fn mk_scan_entry(id: u128, name: &str) -> deskr_platform::ScannedEntry {
    deskr_platform::ScannedEntry {
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id: id,
        },
        path: PathBuf::from(format!(r"C:\Users\u\Desktop\{name}")),
        file_name: name.into(),
        extension: "txt".into(),
        kind: deskr_core::ItemKind::File,
        metadata: deskr_core::ItemMetadata::default(),
        is_hidden: false,
        is_system: false,
        is_directory: false,
    }
}

fn mk_shell_entry(id: u128, name: &str, pos: (i32, i32)) -> deskr_core::JournaledDesktopItem {
    deskr_core::JournaledDesktopItem {
        identity: ShellItemIdentity::filesystem(
            Some(FileObjectId {
                volume_serial: 1,
                file_id_128: id,
            }),
            &format!(r"C:\Users\u\Desktop\{name}"),
            false,
        ),
        display_name: name.into(),
        original_pos_px: Some(pos),
        monitor_id: Some("MON-1".into()),
        dpi: 96,
        hidden_in_box: None,
    }
}

#[test]
fn live_shell_activation_suppresses_offscreen_and_hidden_icons_and_beats_stale_saved() {
    use deskr_features::unboxed_items::compute_unboxed_entries;
    use deskr_platform::DesktopFolders;

    let mons = vec![MonitorDescriptor {
        stable_id: "MON-1".into(),
        bounds_px: RectI32::new(0, 0, 1920, 1080),
        work_area_px: RectI32::new(0, 0, 1920, 1032),
        dpi: 96,
        is_primary: true,
    }];
    let scanned = vec![
        mk_scan_entry(1, "VisibleA.txt"),
        mk_scan_entry(2, "VisibleB.txt"),
        mk_scan_entry(3, "ParkedByOtherApp.txt"),
        mk_scan_entry(4, "HiddenFromExplorer.txt"),
    ];
    let live_shell = vec![
        mk_shell_entry(1, "VisibleA.txt", (14, 2)),
        mk_shell_entry(2, "VisibleB.txt", (166, 202)),
        mk_shell_entry(3, "ParkedByOtherApp.txt", (-10_000, -10_000)),
    ];
    let doc = DesktopDocument::new(4);
    let mut saved = BTreeMap::new();
    saved.insert(stable_identity_key(&live_shell[0].identity), (900, 700));
    let suppressed = crate::host_unboxed::sync_live::reconcile_live_shell_activation(
        &scanned,
        &live_shell,
        doc.state(),
        &mons,
        &mut saved,
    );
    let mut entries = compute_unboxed_entries(&scanned, &live_shell, &doc);
    crate::host_unboxed::sync_live::retain_visible_unboxed_entries(
        &mut entries,
        &suppressed,
        &mons,
    );
    let names: Vec<&str> = entries.iter().map(|e| e.display_name.as_str()).collect();
    assert_eq!(names, vec!["VisibleA.txt", "VisibleB.txt"]);

    let grid = DesktopGridSpec::for_work_area(mons[0].work_area_px, 96);
    let (placed, _) = reconcile_unboxed_layout(&entries, &mut saved, &grid);
    assert_eq!(placed[0].1, grid.cell_rect(0, 0));
    assert_eq!(placed[1].1, grid.cell_rect(2, 2));
    assert_eq!(grid.icon_rect(0, 0).x, 14);
    assert_eq!(grid.icon_rect(2, 2).x, 166);

    let folders = DesktopFolders {
        user_desktop: PathBuf::from(r"C:\Users\u\Desktop"),
        public_desktop: None,
    };
    assert!(!crate::host_input_actions::workspace_has_desktop_items(
        doc.state(),
        Some(&folders)
    ));
}
