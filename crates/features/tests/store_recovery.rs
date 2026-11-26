//! Integration tests for `RedbStore` recovery, `portable.flag`, migrations, and debounce.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deskr_core::{
    BoxPlacement, DesktopDocument, IconSourceKey, ItemKind, ItemMetadata, ItemObservation,
    MonitorDescriptor, MonitorTopologyKey, PORTABLE_FLAG_FILE, RectDip, RectI32, StoragePaths,
    WorkspaceState,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::store::{RedbStore, StoreError, StoreOpenOutcome};
use deskr_features::store_migrations::{
    BOXES_TABLE, SCHEMA_META_TABLE, SCHEMA_VERSION_KEY, SNAPSHOTS_TABLE,
};
use redb::{Builder, ReadableDatabase, ReadableTable, TableDefinition};

static INT_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_root(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = INT_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "deskr_feat_store_{label}_{}_{seq}_{nanos}",
        std::process::id()
    ))
}

fn sample_placement() -> BoxPlacement {
    BoxPlacement {
        monitor_id: "DISPLAY1".into(),
        rect_dip: RectDip {
            x: 16.0,
            y: 16.0,
            width: 300.0,
            height: 220.0,
        },
        z_order: 0,
        frozen: false,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    }
}

#[test]
fn portable_store_recovers_from_zero_byte_primary_and_coalesces_debounced_writes() {
    let base = temp_root("portable_debounce");
    let exe_dir = base.join("exe");
    let local_app_data = base.join("local");
    assert!(fs::create_dir_all(&exe_dir).is_ok());
    assert!(fs::write(exe_dir.join(PORTABLE_FLAG_FILE), b"").is_ok());

    let paths = StoragePaths::resolve(Some(&exe_dir), Some(&local_app_data));
    assert!(paths.is_portable);

    let mut doc = DesktopDocument::default();
    let (_, _) = doc
        .create_box("Inbox", "Main", sample_placement())
        .expect("create box");

    {
        let store = RedbStore::open_or_create(&paths.store_db).expect("open store");
        let mut debouncer = DebouncedPersistence::new(Duration::from_secs(10));
        for sec in 0..10u64 {
            debouncer.mark_dirty(Duration::from_secs(sec));
            let wrote = debouncer
                .poll_flush(Duration::from_secs(sec), &store, &doc)
                .expect("poll");
            assert!(!wrote);
        }
        assert!(
            debouncer
                .poll_flush(Duration::from_secs(10), &store, &doc)
                .expect("poll at 10s")
        );
        assert_eq!(debouncer.flush_count(), 1);
    }

    // Simulate 0-byte truncated primary -> quarantine and recover from .bak.
    assert!(fs::write(&paths.store_db, b"").is_ok());
    let recovered = RedbStore::open_or_create(&paths.store_db).expect("recover");
    assert!(matches!(
        recovered.open_outcome(),
        StoreOpenOutcome::RecoveredFromBackup { .. }
    ));
    let loaded = recovered.load_document(20).expect("load");
    assert_eq!(loaded.state(), doc.state());

    drop(recovered);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn migrates_v0_store_with_backup_and_rejects_corrupt_without_backup() {
    let base = temp_root("migrate_v0");
    assert!(fs::create_dir_all(&base).is_ok());
    let db_path = base.join("deskr.redb");

    // Seed a v0 store containing schema_version = 0 and a serialized WorkspaceState.
    let mut doc = DesktopDocument::default();
    let _ = doc.create_box("Work", "Tab1", sample_placement());
    let ws_bytes = serde_json::to_vec(doc.state()).expect("serialize state");
    {
        let raw_db = Builder::new().create(&db_path).expect("create v0");
        let w = raw_db.begin_write().expect("begin write");
        {
            let mut meta = w.open_table(SCHEMA_META_TABLE).expect("meta");
            meta.insert(SCHEMA_VERSION_KEY, 0u32.to_le_bytes().as_slice())
                .expect("v0");
            let mut boxes = w.open_table(BOXES_TABLE).expect("boxes");
            boxes
                .insert("workspace_state", ws_bytes.as_slice())
                .expect("ws");
            let snaps: TableDefinition<'_, u64, &[u8]> = TableDefinition::new("snapshots");
            let _ = w.open_table(snaps);
        }
        w.commit().expect("commit v0");
    }

    let migrated = RedbStore::open_or_create(&db_path).expect("migrate v0->v1");
    assert!(migrated.backup_file_path().is_file());
    let loaded: WorkspaceState = migrated.load_workspace_state().expect("load state");
    assert_eq!(&loaded, doc.state());
    {
        let db_check = Builder::new().open_read_only(&db_path);
        assert!(db_check.is_err()); // ExclusiveWriter lock is held by `migrated`
    }
    drop(migrated);

    // Corrupt primary with no .bak fails cleanly with CorruptNoBackup.
    let no_bak_db = base.join("no_bak.redb");
    assert!(fs::write(&no_bak_db, b"corrupt_bytes").is_ok());
    let err = RedbStore::open_or_create(&no_bak_db).err();
    assert!(matches!(err, Some(StoreError::CorruptNoBackup { .. })));

    let ro = Builder::new().open_read_only(&db_path).expect("reopen ro");
    let r = ro.begin_read().expect("read");
    let meta = r.open_table(SCHEMA_META_TABLE).expect("meta");
    let ver = meta.get(SCHEMA_VERSION_KEY).expect("get").expect("present");
    assert_eq!(ver.value(), &1u32.to_le_bytes());

    drop(r);
    drop(ro);
    let _ = fs::remove_dir_all(&base);
}

fn monitor_desc(id: &str, x: i32, primary: bool) -> MonitorDescriptor {
    MonitorDescriptor {
        stable_id: id.into(),
        bounds_px: RectI32 {
            x,
            y: 0,
            width: 1920,
            height: 1080,
        },
        work_area_px: RectI32 {
            x,
            y: 0,
            width: 1920,
            height: 1032,
        },
        dpi: 96,
        is_primary: primary,
    }
}

#[test]
fn persists_and_loads_non_empty_topology_layouts_via_redb() {
    let base = temp_root("topology_layouts");
    assert!(fs::create_dir_all(&base).is_ok());
    let db_path = base.join("deskr.redb");

    let mut doc = DesktopDocument::default();
    let (b1, t1) = doc
        .create_box("Work", "Main", sample_placement())
        .expect("b1");
    let (b2, _) = doc
        .create_box("Media", "Clips", sample_placement())
        .expect("b2");
    let _ = doc.add_item(
        t1,
        ItemObservation {
            source: IconSourceKey::FileId {
                volume_serial: 1,
                file_id: 77,
            },
            path: r"C:\Desktop\notes.txt".into(),
            display_name: "notes.txt".into(),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
        },
        100,
    );
    let k1 = MonitorTopologyKey::from_monitors(&[monitor_desc("DISPLAY1", 0, true)]);
    let k2 = MonitorTopologyKey::from_monitors(&[
        monitor_desc("DISPLAY1", 0, true),
        monitor_desc("DISPLAY2", 1920, false),
    ]);
    doc.set_box_placement(Some(&k1), b1, sample_placement())
        .expect("set k1 b1");
    doc.set_box_placement(Some(&k2), b1, sample_placement())
        .expect("set k2 b1");
    doc.set_box_placement(Some(&k2), b2, sample_placement())
        .expect("set k2 b2");
    doc.create_named_snapshot("with_topos", 200).expect("snap");

    let store = RedbStore::open_or_create(&db_path).expect("open");
    store
        .save_document(&doc)
        .expect("save with topology_layouts");
    drop(store);

    let reopened = RedbStore::open_or_create(&db_path).expect("reopen");
    let loaded = reopened.load_document(20).expect("load");
    assert_eq!(loaded.state(), doc.state());
    assert_eq!(loaded.snapshots(), doc.snapshots());
    assert!(loaded.state().validate_invariants().is_ok());

    drop(reopened);
    let _ = fs::remove_dir_all(&base);
}

fn seed_valid_store(db_path: &std::path::Path) -> (DesktopDocument, u64) {
    let mut doc = DesktopDocument::default();
    if let Err(err) = doc.create_box("Saved", "Tab", sample_placement()) {
        panic!("create box failed: {err}");
    }
    let snap_id = match doc.create_named_snapshot("lkg", 100) {
        Ok(id) => id,
        Err(err) => panic!("create snapshot failed: {err}"),
    };
    let store = match RedbStore::open_or_create(db_path) {
        Ok(s) => s,
        Err(err) => panic!("open store failed: {err}"),
    };
    if let Err(err) = store.save_document(&doc) {
        panic!("save doc failed: {err}");
    }
    (doc, snap_id.0)
}

#[test]
fn recovers_from_bak_when_primary_deleted_or_snapshot_json_corrupt() {
    let base = temp_root("recovery_missing_snap");
    assert!(fs::create_dir_all(&base).is_ok());
    let db_path = base.join("deskr.redb");
    let (doc, snap_id) = seed_valid_store(&db_path);

    fs::remove_file(&db_path).expect("delete primary");
    let rec_missing = RedbStore::open_or_create(&db_path).expect("recover missing primary");
    assert!(matches!(
        rec_missing.open_outcome(),
        StoreOpenOutcome::RecoveredFromBackup { .. }
    ));
    assert_eq!(
        rec_missing.load_document(20).expect("load").state(),
        doc.state()
    );
    drop(rec_missing);

    {
        let raw = Builder::new().open(&db_path).expect("open raw");
        let w = raw.begin_write().expect("begin write");
        {
            let mut snaps = w.open_table(SNAPSHOTS_TABLE).expect("snaps");
            snaps
                .insert(snap_id, b"{not-valid-json".as_slice())
                .expect("corrupt snap");
        }
        w.commit().expect("commit corrupt snap");
    }
    let rec_snap = RedbStore::open_or_create(&db_path).expect("recover corrupt snap");
    assert!(matches!(
        rec_snap.open_outcome(),
        StoreOpenOutcome::RecoveredFromBackup { .. }
    ));
    assert_eq!(
        rec_snap.load_document(20).expect("load").snapshots(),
        doc.snapshots()
    );
    drop(rec_snap);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn corrupt_v0_workspace_state_triggers_bak_recovery_without_bumping_schema() {
    let base = temp_root("recovery_v0_corrupt");
    assert!(fs::create_dir_all(&base).is_ok());
    let db_path = base.join("deskr.redb");
    let (doc, _) = seed_valid_store(&db_path);

    fs::remove_file(&db_path).expect("remove primary for v0");
    {
        let raw = Builder::new().create(&db_path).expect("create v0");
        let w = raw.begin_write().expect("begin write");
        {
            let mut meta = w.open_table(SCHEMA_META_TABLE).expect("meta");
            meta.insert(SCHEMA_VERSION_KEY, 0u32.to_le_bytes().as_slice())
                .expect("v0");
            let mut boxes = w.open_table(BOXES_TABLE).expect("boxes");
            boxes
                .insert("workspace_state", b"{corrupt-v0-ws".as_slice())
                .expect("corrupt v0 ws");
        }
        w.commit().expect("commit corrupt v0");
    }
    let rec_v0 = RedbStore::open_or_create(&db_path).expect("recover corrupt v0");
    assert!(matches!(
        rec_v0.open_outcome(),
        StoreOpenOutcome::RecoveredFromBackup { .. }
    ));
    assert_eq!(rec_v0.load_document(20).expect("load").state(), doc.state());
    drop(rec_v0);
    let _ = fs::remove_dir_all(&base);
}
