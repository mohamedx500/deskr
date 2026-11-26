use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deskr_core::{
    BoxPlacement, DesktopDocument, IconSourceKey, ItemKind, ItemMetadata, ItemObservation, RectDip,
};
use redb::{Builder, TableDefinition};

use crate::persistence::DebouncedPersistence;
use crate::store::{IconCacheIndexEntry, RedbStore, StoreError, StoreOpenOutcome};
use crate::store_migrations::{SCHEMA_META_TABLE, SCHEMA_VERSION_KEY};

static STORE_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_db_path(label: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = STORE_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "deskr_store_{label}_{}_{seq}_{nanos}",
        std::process::id()
    ));
    let db = dir.join("deskr.redb");
    (dir, db)
}

fn sample_doc() -> DesktopDocument {
    let mut doc = DesktopDocument::default();
    let (_, tab) = doc
        .create_box(
            "Projects",
            "Main",
            BoxPlacement {
                monitor_id: "DISPLAY1".into(),
                rect_dip: RectDip {
                    x: 40.0,
                    y: 40.0,
                    width: 320.0,
                    height: 240.0,
                },
                z_order: 0,
                frozen: false,
                rolled_up: false,
                visible: true,
                ..BoxPlacement::default()
            },
        )
        .expect("create box");
    doc.add_item(
        tab,
        ItemObservation {
            source: IconSourceKey::FileId {
                volume_serial: 1,
                file_id: 42,
            },
            path: r"C:\Desktop\readme.md".into(),
            display_name: "readme.md".into(),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
        },
        100,
    )
    .expect("add item");
    doc.create_named_snapshot("snap1", 200).expect("named snap");
    doc
}

#[test]
fn document_and_icon_index_round_trip_through_redb_store() {
    let (dir, db_path) = temp_db_path("roundtrip");
    let doc = sample_doc();
    {
        let store = RedbStore::open_or_create(&db_path).expect("open store");
        assert_eq!(store.open_outcome(), &StoreOpenOutcome::Opened);
        store.save_document(&doc).expect("save doc");
        assert!(store.backup_file_path().is_file());

        let idx = IconCacheIndexEntry {
            key_id: "1:42:48:0".into(),
            source: IconSourceKey::FileId {
                volume_serial: 1,
                file_id: 42,
            },
            target_px: 48,
            kind_tag: 0,
            byte_len: 9216,
            last_used_epoch_secs: 500,
            content_stamp: Some((100, 200)),
        };
        store.upsert_icon_index(&idx).expect("upsert icon index");
    }

    let reopened = RedbStore::open_or_create(&db_path).expect("reopen");
    let loaded = reopened.load_document(20).expect("load doc");
    assert_eq!(loaded.state(), doc.state());
    assert_eq!(loaded.snapshots(), doc.snapshots());
    let icons = reopened.list_icon_index().expect("list icon index");
    assert_eq!(icons.len(), 1);
    assert_eq!(icons[0].key_id, "1:42:48:0");
    assert!(reopened.remove_icon_index("1:42:48:0").expect("remove"));
    assert!(reopened.list_icon_index().expect("list empty").is_empty());

    drop(reopened);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_primary_recovers_from_bak_and_rejects_future_schema_version() {
    let (dir, db_path) = temp_db_path("recovery");
    let doc = sample_doc();
    {
        let store = RedbStore::open_or_create(&db_path).expect("create");
        store.save_document(&doc).expect("save");
    }

    // Corrupt primary with garbage bytes -> quarantines primary and recovers from .bak.
    assert!(fs::write(&db_path, b"not-a-valid-redb-file").is_ok());
    let recovered = RedbStore::open_or_create(&db_path).expect("recover from bak");
    assert!(matches!(
        recovered.open_outcome(),
        StoreOpenOutcome::RecoveredFromBackup {
            quarantined_primary
        } if quarantined_primary.is_file()
    ));
    let loaded = recovered.load_document(20).expect("load recovered");
    assert_eq!(loaded.state(), doc.state());
    drop(recovered);

    // Unsupported future schema version -> explicit UnsupportedSchemaVersion error.
    let future_db = Builder::new().create(&db_path).expect("open raw");
    {
        let w = future_db.begin_write().expect("begin write");
        {
            let mut t = w.open_table(SCHEMA_META_TABLE).expect("open meta");
            t.insert(SCHEMA_VERSION_KEY, 99u32.to_le_bytes().as_slice())
                .expect("insert v99");
            let boxes_def: TableDefinition<'_, &str, &[u8]> = TableDefinition::new("boxes");
            let _ = w.open_table(boxes_def);
        }
        w.commit().expect("commit");
    }
    drop(future_db);
    assert!(matches!(
        RedbStore::open_or_create(&db_path),
        Err(StoreError::UnsupportedSchemaVersion {
            found: 99,
            expected: 1
        })
    ));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn debounced_persistence_coalesces_writes_to_at_most_once_per_10s() {
    let (dir, db_path) = temp_db_path("debounce");
    let store = RedbStore::open_or_create(&db_path).expect("create");
    let doc = sample_doc();
    let mut debouncer = DebouncedPersistence::new(Duration::from_secs(2));
    assert_eq!(debouncer.min_interval(), Duration::from_secs(10));

    debouncer.mark_dirty(Duration::from_secs(0));
    assert!(
        !debouncer
            .poll_flush(Duration::from_secs(5), &store, &doc)
            .expect("poll 5s")
    );
    assert!(
        !debouncer
            .poll_flush(Duration::from_secs(9), &store, &doc)
            .expect("poll 9s")
    );
    assert_eq!(debouncer.flush_count(), 0);

    assert!(
        debouncer
            .poll_flush(Duration::from_secs(10), &store, &doc)
            .expect("poll 10s")
    );
    assert_eq!(debouncer.flush_count(), 1);
    assert!(!debouncer.is_dirty());

    drop(store);
    let _ = fs::remove_dir_all(&dir);
}
