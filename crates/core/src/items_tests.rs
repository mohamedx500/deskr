use super::*;

fn sample_item(id: u64, source: IconSourceKey, path: &str, name: &str) -> ItemRef {
    ItemRef {
        id: ItemId(id),
        source,
        path: path.to_owned(),
        display_name: name.to_owned(),
        kind: ItemKind::File,
        availability: ItemAvailability::Available,
        metadata: ItemMetadata {
            size_bytes: 1024,
            item_type: "txt".to_owned(),
            created_epoch_secs: 100,
            modified_epoch_secs: 200,
            added_epoch_secs: 300,
            usage_count: 5,
        },
        manual_order: 0,
    }
}

#[test]
fn normalize_path_key_folds_slashes_trailing_separators_and_case() {
    assert_eq!(
        normalize_path_key(r"  C:\Users\Alice\Desktop\Note.TXT\ "),
        "c:/users/alice/desktop/note.txt"
    );
    assert_eq!(normalize_path_key(r"C:\"), "c:/");
    assert_eq!(normalize_path_key("/"), "/");
    assert_eq!(normalize_path_key(""), "");
}

#[test]
fn normalize_path_key_collapses_dot_dotdot_duplicate_slashes_and_unc() {
    assert_eq!(
        normalize_path_key(r"C:\Users\Bob\..\Alice\.\Desktop\\a.txt"),
        "c:/users/alice/desktop/a.txt"
    );
    assert_eq!(normalize_path_key(r"C:\..\..\Windows\"), "c:/windows");
    assert_eq!(normalize_path_key(r"C:\..\.."), "c:/");
    assert_eq!(
        normalize_path_key(r"\\Server\Share\Folder\..\File.txt"),
        "//server/share/file.txt"
    );
    assert_eq!(
        normalize_path_key(r"\\server\share\..\..\x"),
        "//server/share/x"
    );
    assert_eq!(normalize_path_key(r"\\server\share\"), "//server/share");
    assert_eq!(
        normalize_path_key(r"\\server\share\..\.."),
        "//server/share"
    );
    assert_eq!(normalize_path_key("///a/b"), "/a/b");
    assert_eq!(normalize_path_key("///"), "/");
    assert_eq!(normalize_path_key(r"a\b\..\c\.\d//e/"), "a/c/d/e");
    assert_eq!(normalize_path_key(r"../a/../b"), "../b");
    assert_eq!(normalize_path_key("./."), ".");
}

#[test]
fn normalize_path_key_preserves_extended_unc_prefix() {
    assert_eq!(
        normalize_path_key(r"\\?\UNC\Server\Share\..\..\x"),
        "//?/unc/server/share/x"
    );
    assert_eq!(
        normalize_path_key(r"\\?\UNC\Server\Share\..\.."),
        "//?/unc/server/share"
    );
    assert_eq!(
        normalize_path_key(r"\\?\unc\server\share\"),
        "//?/unc/server/share"
    );
    assert_eq!(normalize_path_key(r"\\?\C:\a\..\b"), "//?/c:/b");
}

#[test]
fn reconcile_tracks_rename_via_file_id_and_restores_availability() {
    let mut items = BTreeMap::new();
    let key = IconSourceKey::FileId {
        volume_serial: 0xAA,
        file_id: 0x1234,
    };
    let mut existing = sample_item(1, key.clone(), r"C:\Desktop\old.txt", "old.txt");
    existing.availability = ItemAvailability::Missing {
        missing_since_epoch_secs: 500,
    };
    items.insert(ItemId(1), existing);

    let matched = reconcile_observed_item(
        &mut items,
        ItemObservation {
            source: key,
            path: r"C:\Desktop\renamed.txt".to_owned(),
            display_name: "renamed.txt".to_owned(),
            kind: ItemKind::File,
            metadata: ItemMetadata {
                size_bytes: 2048,
                item_type: "txt".to_owned(),
                created_epoch_secs: 100,
                modified_epoch_secs: 900,
                added_epoch_secs: 0,
                usage_count: 1,
            },
        },
    );
    assert_eq!(matched, Some(ItemId(1)));
    let updated = &items[&ItemId(1)];
    assert_eq!(updated.path, r"C:\Desktop\renamed.txt");
    assert_eq!(updated.display_name, "renamed.txt");
    assert_eq!(updated.availability, ItemAvailability::Available);
    assert_eq!(updated.metadata.added_epoch_secs, 300);
    assert_eq!(updated.metadata.usage_count, 5);
}

#[test]
fn reconcile_falls_back_to_normalized_path_and_upgrades_to_file_id() {
    let mut items = BTreeMap::new();
    items.insert(
        ItemId(2),
        sample_item(
            2,
            IconSourceKey::Path(r"C:\Desktop\doc.pdf".to_owned()),
            r"C:\Desktop\doc.pdf",
            "doc.pdf",
        ),
    );
    let upgraded_key = IconSourceKey::FileId {
        volume_serial: 7,
        file_id: 99,
    };
    let matched = reconcile_observed_item(
        &mut items,
        ItemObservation {
            source: upgraded_key.clone(),
            path: r"c:/desktop/DOC.PDF".to_owned(),
            display_name: "DOC.PDF".to_owned(),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
        },
    );
    assert_eq!(matched, Some(ItemId(2)));
    assert_eq!(items[&ItemId(2)].source, upgraded_key);
}

#[test]
fn mark_missing_sets_timestamp_once_and_errors_for_unknown_item() {
    let mut items = BTreeMap::new();
    items.insert(
        ItemId(3),
        sample_item(3, IconSourceKey::Path("a".into()), "a", "a"),
    );
    assert!(mark_missing(&mut items, ItemId(3), 1000).is_ok());
    assert!(mark_missing(&mut items, ItemId(3), 2000).is_ok());
    assert_eq!(
        items[&ItemId(3)].availability,
        ItemAvailability::Missing {
            missing_since_epoch_secs: 1000
        }
    );
    assert!(matches!(
        mark_missing(&mut items, ItemId(999), 1000),
        Err(CoreError::NotFound(_))
    ));
}

#[test]
fn reconcile_does_not_clobber_distinct_file_id_on_case_insensitive_path_collision() {
    let mut items = BTreeMap::new();
    let existing_key = IconSourceKey::FileId {
        volume_serial: 1,
        file_id: 100,
    };
    items.insert(
        ItemId(1),
        sample_item(
            1,
            existing_key.clone(),
            r"C:\Desktop\Report.txt",
            "Report.txt",
        ),
    );

    let collision = reconcile_observed_item(
        &mut items,
        ItemObservation {
            source: IconSourceKey::FileId {
                volume_serial: 1,
                file_id: 200,
            },
            path: "c:/desktop/report.txt".to_owned(),
            display_name: "report.txt".to_owned(),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
        },
    );
    assert_eq!(collision, None);
    assert_eq!(items[&ItemId(1)].source, existing_key);

    // Path-only fallback observation still reconciles metadata without losing FileId.
    let path_match = reconcile_observed_item(
        &mut items,
        ItemObservation {
            source: IconSourceKey::Path("c:/desktop/report.txt".to_owned()),
            path: "c:/desktop/report.txt".to_owned(),
            display_name: "Report.txt".to_owned(),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
        },
    );
    assert_eq!(path_match, Some(ItemId(1)));
    assert_eq!(items[&ItemId(1)].source, existing_key);
}

#[test]
fn normalize_path_key_handles_multibyte_extended_and_unc_paths_without_panicking() {
    assert_eq!(normalize_path_key(r"\\?\C:\ü"), "//?/c:/ü");
    assert_eq!(
        normalize_path_key(r"\\?\C:\مجلد\ملف.txt"),
        "//?/c:/مجلد/ملف.txt"
    );
    assert_eq!(normalize_path_key(r"\\?\D:\中\..\a.txt"), "//?/d:/a.txt");
    assert_eq!(normalize_path_key(r"\\?\C:\Ä\..\Ö.txt"), "//?/c:/ö.txt");
    assert_eq!(normalize_path_key(r"\\?\ü"), "//?/ü");
    assert_eq!(normalize_path_key(r"\\?\ü\..\a.txt"), "//?/ü/a.txt");
    assert_eq!(
        normalize_path_key(r"\\?\UNC\مجلد\مشاركة\..\a.txt"),
        "//?/unc/مجلد/مشاركة/a.txt"
    );
    assert_eq!(normalize_path_key(r"\\?\UNC\مجلد"), "//?/unc/مجلد");
}
