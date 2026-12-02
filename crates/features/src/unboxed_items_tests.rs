use std::path::PathBuf;

use deskr_core::{
    BoxPlacement, FileObjectId, ItemKind, ItemMetadata, ItemObservation, JournaledDesktopItem,
    RectDip, ShellItemIdentity,
};

use super::*;

fn scan_entry(name: &str, path: &str, file_id: Option<u64>) -> ScannedEntry {
    ScannedEntry {
        source: match file_id {
            Some(id) => IconSourceKey::FileId {
                volume_serial: 1,
                file_id: u128::from(id),
            },
            None => IconSourceKey::Path(path.to_owned()),
        },
        path: PathBuf::from(path),
        file_name: name.to_owned(),
        extension: String::new(),
        kind: ItemKind::File,
        metadata: ItemMetadata::default(),
        is_hidden: false,
        is_system: false,
        is_directory: false,
    }
}

fn sample_boxed_doc() -> DesktopDocument {
    let mut doc = DesktopDocument::new(8);
    let pl = BoxPlacement {
        monitor_id: "MON1".into(),
        rect_dip: RectDip {
            x: 20.0,
            y: 20.0,
            width: 300.0,
            height: 200.0,
        },
        z_order: 0,
        frozen: false,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    };
    let (_b_id, tab_id) = doc.create_box("Work", "All", pl).expect("create_box");
    let obs = ItemObservation {
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id: 10,
        },
        path: r"C:\Users\u\Desktop\boxed.txt".into(),
        display_name: "boxed.txt".into(),
        kind: ItemKind::File,
        metadata: ItemMetadata::default(),
    };
    doc.add_item(tab_id, obs, 100).expect("add_item");
    doc
}

#[test]
fn unboxed_items_excludes_boxed_by_source_and_path_and_lays_out_grid() {
    let doc = sample_boxed_doc();

    let desktop = vec![
        scan_entry(
            "boxed.txt",
            r"C:\Users\u\Desktop\renamed_boxed.txt",
            Some(10),
        ),
        scan_entry("notes.txt", r"C:\Users\u\Desktop\notes.txt", Some(20)),
        scan_entry("notes.txt", r"C:\Users\u\Desktop\notes.txt", Some(20)),
        scan_entry("alpha.lnk", r"C:\Users\Public\Desktop\alpha.lnk", Some(30)),
    ];
    let unboxed = compute_unboxed_items(&desktop, &doc);
    assert_eq!(unboxed.len(), 2);
    assert_eq!(unboxed[0].file_name, "alpha.lnk");
    assert_eq!(unboxed[1].file_name, "notes.txt");

    let work = RectI32::new(0, 0, 1920, 1032);
    let rects = layout_unboxed_grid(&unboxed, work, 96);
    assert_eq!(rects.len(), 2);
    assert!(rects[0].1.y < rects[1].1.y);
}

#[test]
fn unboxed_entries_merge_virtual_shell_items_and_preserve_non_overlapping_positions() {
    let doc = sample_boxed_doc();
    let desktop = vec![
        scan_entry("boxed_renamed.txt", r"C:\Users\u\Desktop\boxed_renamed.txt", Some(10)),
        scan_entry("notes.txt", r"C:\Users\u\Desktop\notes.txt", Some(20)),
        scan_entry("report.pdf", r"C:\Users\u\Desktop\report.pdf", Some(21)),
    ];
    let shell_items = vec![
        JournaledDesktopItem {
            identity: ShellItemIdentity::virtual_shell(
                "::{645FF040-5081-101B-9F08-00AA002F954E}",
            ),
            display_name: "Recycle Bin".into(),
            original_pos_px: Some((16, 16)),
            monitor_id: Some("MON1".into()),
            dpi: 96,
            hidden_in_box: None,
        },
        JournaledDesktopItem {
            identity: ShellItemIdentity::filesystem(
                Some(FileObjectId {
                    volume_serial: 1,
                    file_id_128: 20,
                }),
                r"C:\Users\u\Desktop\notes.txt",
                false,
            ),
            display_name: "notes.txt".into(),
            original_pos_px: Some((220, 160)),
            monitor_id: Some("MON1".into()),
            dpi: 96,
            hidden_in_box: None,
        },
    ];

    let entries = compute_unboxed_entries(&desktop, &shell_items, &doc);
    assert_eq!(entries.len(), 3);
    assert!(entries[0].identity.is_virtual());
    assert_eq!(entries[0].display_name, "Recycle Bin");
    assert_eq!(entries[1].display_name, "notes.txt");
    assert_eq!(entries[1].original_pos_px, Some((220, 160)));
    assert_eq!(entries[2].display_name, "report.pdf");
    assert_eq!(entries[2].original_pos_px, None);

    let work = RectI32::new(0, 0, 1920, 1032);
    let grid = crate::unboxed_grid::DesktopGridSpec::for_work_area(work, 96);
    let rects = layout_unboxed_entries(&entries, work, 96);
    assert_eq!(rects.len(), 3);
    let (c0, r0) = grid.screen_px_to_cell(16, 16);
    let (c1, r1) = grid.screen_px_to_cell(220, 160);
    assert_eq!(rects[0].1, grid.cell_rect(c0, r0));
    assert_eq!(rects[1].1, grid.cell_rect(c1, r1));
    assert!(!rects_overlap(rects[0].1, rects[1].1));
    assert!(!rects_overlap(rects[0].1, rects[2].1));
    assert!(!rects_overlap(rects[1].1, rects[2].1));
}

#[test]
fn sixty_plus_items_with_collisions_and_long_names_have_zero_overlaps_across_dpis() {
    for (dpi, work, exp_w, exp_h) in [
        (96u32, RectI32::new(0, 0, 1920, 1032), 74, 96),
        (144u32, RectI32::new(0, 0, 2880, 1740), 111, 144),
    ] {
        let entries: Vec<UnboxedDesktopEntry> = (0..65usize)
            .map(|i| {
                let name = format!("737569150_122190036902838234_extremely_long_desktop_filename_{i:02}.png");
                let path = format!(r"C:\Users\u\Desktop\{name}");
                // Intentionally collide groups of 5 items onto the same native coordinates.
                let colliding_pos = (i < 45).then_some((((i % 9) as i32) * 90 + 14, ((i % 4) as i32) * 105 + 14));
                UnboxedDesktopEntry {
                    identity: ShellItemIdentity::filesystem(
                        Some(FileObjectId { volume_serial: 1, file_id_128: (i + 1) as u128 }),
                        &path,
                        false,
                    ),
                    source: IconSourceKey::FileId { volume_serial: 1, file_id: (i + 1) as u128 },
                    path: PathBuf::from(path),
                    display_name: name,
                    original_pos_px: colliding_pos,
                    content_stamp: None,
                }
            })
            .collect();

        let placed = layout_unboxed_entries(&entries, work, dpi);
        assert_eq!(placed.len(), 65);
        for (i, (_, a)) in placed.iter().enumerate() {
            assert_eq!((a.width, a.height), (exp_w, exp_h));
            assert!(a.x >= 0 && a.y >= 0);
            assert!(a.x + a.width <= work.width && a.y + a.height <= work.height);
            for (_, b) in placed.iter().skip(i + 1) {
                assert!(!rects_overlap(*a, *b), "overlap at dpi={dpi}: {a:?} vs {b:?}");
            }
        }
    }
}

#[test]
fn moving_desktop_file_into_box_deduplicates_only_moved_item_and_preserves_siblings() {
    let mut doc = DesktopDocument::new(8);
    let (_box_id, tab_id) = doc
        .create_box("New Box", "Main", BoxPlacement::default())
        .expect("create_box");
    let desktop = vec![
        scan_entry(
            "GL.png",
            r"C:\Users\moham\OneDrive\Desktop\GL.png",
            Some(101),
        ),
        scan_entry(
            "production-full.log",
            r"C:\Users\moham\OneDrive\Desktop\production-full.log",
            Some(102),
        ),
        scan_entry(
            "production-full.log.gz",
            r"C:\Users\moham\OneDrive\Desktop\production-full.log.gz",
            Some(103),
        ),
    ];
    for (name, path, fid) in [
        ("GL.png", r"C:\Users\moham\OneDrive\Desktop\GL.png", 101u128),
        (
            "production-full.log",
            r"C:\Users\moham\OneDrive\Desktop\production-full.log",
            102u128,
        ),
    ] {
        let obs = ItemObservation {
            source: IconSourceKey::FileId {
                volume_serial: 1,
                file_id: fid,
            },
            path: path.into(),
            display_name: name.into(),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
        };
        doc.add_item(tab_id, obs, 100).expect("add_item");
    }

    let remaining = compute_unboxed_entries(&desktop, &[], &doc);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].display_name, "production-full.log.gz");
}

fn anchored_fixture() -> (Vec<ScannedEntry>, Vec<JournaledDesktopItem>) {
    let specs = [
        (1u64, "Icon1.txt", (14, 2)),
        (2, "Icon2.txt", (14, 102)),
        (3, "Icon3.txt", (14, 202)),
        (4, "Icon4.txt", (166, 2)),
        (5, "Icon5.txt", (394, 302)),
    ];
    let scanned = specs
        .iter()
        .map(|(id, name, _)| scan_entry(name, &format!(r"C:\Users\u\Desktop\{name}"), Some(*id)))
        .collect();
    let shell = specs
        .iter()
        .map(|(id, name, pos)| JournaledDesktopItem {
            identity: ShellItemIdentity::filesystem(
                Some(FileObjectId { volume_serial: 1, file_id_128: u128::from(*id) }),
                &format!(r"C:\Users\u\Desktop\{name}"),
                false,
            ),
            display_name: (*name).to_owned(),
            original_pos_px: Some(*pos),
            monitor_id: Some("MON1".into()),
            dpi: 96,
            hidden_in_box: None,
        })
        .collect();
    (scanned, shell)
}

#[test]
fn moving_icon_into_box_leaves_empty_gap_and_keeps_all_other_icons_fixed() {
    use crate::unboxed_grid::{DesktopGridSpec, reconcile_unboxed_layout};

    let (scanned, shell) = anchored_fixture();
    let work = RectI32::new(0, 0, 1920, 1032);
    let native_pts: Vec<(i32, i32)> = shell.iter().filter_map(|s| s.original_pos_px).collect();
    let grid = DesktopGridSpec::from_native_positions(work, 96, &native_pts);
    assert_eq!((grid.origin_x_px, grid.origin_y_px, grid.step_x_px, grid.step_y_px), (14, 2, 76, 100));

    let mut doc = DesktopDocument::new(8);
    let (_box_id, tab_id) = doc.create_box("Box", "Main", BoxPlacement::default()).expect("box");
    let mut saved = BTreeMap::new();

    let entries_before = compute_unboxed_entries(&scanned, &shell, &doc);
    let (placed_before, _) = reconcile_unboxed_layout(&entries_before, &mut saved, &grid);
    let pos_before: BTreeMap<String, (i32, i32)> = placed_before
        .iter()
        .map(|&(idx, r)| (entries_before[idx].display_name.clone(), (r.x, r.y)))
        .collect();
    assert_eq!(pos_before["Icon1.txt"], (14, 2));
    assert_eq!(pos_before["Icon2.txt"], (14, 102));
    assert_eq!(pos_before["Icon3.txt"], (14, 202));
    assert_eq!(pos_before["Icon4.txt"], (166, 2));
    assert_eq!(pos_before["Icon5.txt"], (394, 302));

    // Move Icon #2 into Box -> must leave (14, 102) empty and never move #1, #3, #4, or #5.
    doc.add_item(tab_id, scanned[1].to_observation(), 100).expect("add icon 2");
    let entries_after = compute_unboxed_entries(&scanned, &shell, &doc);
    let (placed_after, _) = reconcile_unboxed_layout(&entries_after, &mut saved, &grid);
    let pos_after: BTreeMap<String, (i32, i32)> = placed_after
        .iter()
        .map(|&(idx, r)| (entries_after[idx].display_name.clone(), (r.x, r.y)))
        .collect();

    assert_eq!(pos_after.len(), 4);
    for keep in ["Icon1.txt", "Icon3.txt", "Icon4.txt", "Icon5.txt"] {
        assert_eq!(pos_after[keep], pos_before[keep], "{keep} shifted unexpectedly");
    }
    assert!(!pos_after.values().any(|&p| p == (14, 102)), "Icon2 slot must remain empty");
}

#[test]
fn adding_brand_new_sixth_file_never_moves_existing_anchored_icons() {
    use crate::unboxed_grid::{DesktopGridSpec, reconcile_unboxed_layout};

    let (mut scanned, mut shell) = anchored_fixture();
    let work = RectI32::new(0, 0, 1920, 1032);
    let grid = DesktopGridSpec::for_work_area(work, 96);
    let mut doc = DesktopDocument::new(8);
    let (_box_id, tab_id) = doc.create_box("Box", "Main", BoxPlacement::default()).expect("box");
    let mut saved = BTreeMap::new();

    let initial = compute_unboxed_entries(&scanned, &shell, &doc);
    let (placed0, _) = reconcile_unboxed_layout(&initial, &mut saved, &grid);
    let orig: BTreeMap<String, (i32, i32)> = placed0
        .iter()
        .map(|&(idx, r)| (initial[idx].display_name.clone(), (r.x, r.y)))
        .collect();

    // Box icon #2 so only #1, #3, #4, #5 are visible on desktop.
    doc.add_item(tab_id, scanned[1].to_observation(), 100).expect("box icon 2");
    // Add a brand-new 6th file with NO Explorer position AND a colliding 7th file sorting first.
    scanned.push(scan_entry("000_BrandNew.txt", r"C:\Users\u\Desktop\000_BrandNew.txt", Some(6)));
    scanned.push(scan_entry("001_Colliding.txt", r"C:\Users\u\Desktop\001_Colliding.txt", Some(7)));
    shell.push(JournaledDesktopItem {
        identity: ShellItemIdentity::filesystem(
            Some(FileObjectId { volume_serial: 1, file_id_128: 7 }),
            r"C:\Users\u\Desktop\001_Colliding.txt",
            false,
        ),
        display_name: "001_Colliding.txt".into(),
        original_pos_px: Some((14, 2)), // Intentionally collides with anchored Icon1!
        monitor_id: Some("MON1".into()),
        dpi: 96,
        hidden_in_box: None,
    });

    let updated = compute_unboxed_entries(&scanned, &shell, &doc);
    let (placed1, _) = reconcile_unboxed_layout(&updated, &mut saved, &grid);
    let after: BTreeMap<String, (i32, i32)> = placed1
        .iter()
        .map(|&(idx, r)| (updated[idx].display_name.clone(), (r.x, r.y)))
        .collect();

    assert_eq!(after.len(), 6);
    for keep in ["Icon1.txt", "Icon3.txt", "Icon4.txt", "Icon5.txt"] {
        assert_eq!(after[keep], orig[keep], "{keep} displaced by new file");
    }
    assert_ne!(after["000_BrandNew.txt"], orig["Icon1.txt"]);
    assert_ne!(after["001_Colliding.txt"], orig["Icon1.txt"]);
    assert_ne!(after["000_BrandNew.txt"], after["001_Colliding.txt"]);
}
