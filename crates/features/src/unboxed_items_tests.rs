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
    let rects = layout_unboxed_entries(&entries, work, 96);
    assert_eq!(rects.len(), 3);
    // Recycle Bin kept native (16, 16), notes.txt kept native (220, 160), report.pdf placed without overlap.
    assert_eq!((rects[0].1.x, rects[0].1.y), (16, 16));
    assert_eq!((rects[1].1.x, rects[1].1.y), (220, 160));
    assert!(!rects_overlap(rects[0].1, rects[2].1));
    assert!(!rects_overlap(rects[1].1, rects[2].1));
}
