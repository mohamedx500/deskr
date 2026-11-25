//! `redb` table definitions, schema versioning, and backup/migration helpers.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use deskr_core::{SnapshotRecord, WorkspaceState};
use redb::{Builder, Database, ReadableDatabase, ReadableTable, TableDefinition};

use crate::store::StoreError;

/// Current embedded store schema version.
pub const CURRENT_STORE_SCHEMA_VERSION: u32 = 1;
/// Bounded `redb` page cache (`512 KiB`) per ADR-0005.
pub const REDB_CACHE_SIZE_BYTES: usize = 512 * 1024;

/// Metadata table storing `"schema_version"` and store counters.
pub const SCHEMA_META_TABLE: TableDefinition<'_, &str, &[u8]> = TableDefinition::new("schema_meta");
/// Boxes and workspace state table (`"workspace_state"` + `"box:{id}"`).
pub const BOXES_TABLE: TableDefinition<'_, &str, &[u8]> = TableDefinition::new("boxes");
/// Snapshots table keyed by [`deskr_core::SnapshotId`] raw `u64`.
pub const SNAPSHOTS_TABLE: TableDefinition<'_, u64, &[u8]> = TableDefinition::new("snapshots");
/// Bounded on-disk icon cache metadata index keyed by canonical cache key ID.
pub const ICON_CACHE_INDEX_TABLE: TableDefinition<'_, &str, &[u8]> =
    TableDefinition::new("icon_cache_index");

/// Schema version key inside [`SCHEMA_META_TABLE`].
pub const SCHEMA_VERSION_KEY: &str = "schema_version";
/// Active workspace state key inside [`BOXES_TABLE`].
pub const WORKSPACE_STATE_KEY: &str = "workspace_state";

static STORE_TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Opens an existing `redb` file with integrity checks or initializes a fresh database.
pub(crate) fn open_redb_checked(path: &Path, create_new: bool) -> Result<Database, StoreError> {
    let mut builder = Builder::new();
    builder
        .set_cache_size(REDB_CACHE_SIZE_BYTES)
        .set_check_integrity_on_open(true);
    let db = if create_new {
        builder.create(path)
    } else {
        builder.open(path)
    };
    db.map_err(|err| StoreError::Database(format!("failed to open '{}': {err}", path.display())))
}

/// Ensures `db` is at [`CURRENT_STORE_SCHEMA_VERSION`], migrating `v0` -> `v1` with backup.
pub(crate) fn ensure_migrated(db: &Database, db_path: &Path) -> Result<(), StoreError> {
    let version = read_schema_version(db)?;
    match version {
        Some(CURRENT_STORE_SCHEMA_VERSION) => verify_tables_readable(db),
        Some(found) if found > CURRENT_STORE_SCHEMA_VERSION => {
            Err(StoreError::UnsupportedSchemaVersion {
                found,
                expected: CURRENT_STORE_SCHEMA_VERSION,
            })
        }
        Some(0) | None => {
            validate_existing_payloads(db)?;
            if db_path.is_file() && version == Some(0) {
                export_database_backup(db, &backup_path(db_path))?;
            }
            initialize_v1_schema(db)?;
            verify_tables_readable(db)
        }
        Some(other) => Err(StoreError::UnsupportedSchemaVersion {
            found: other,
            expected: CURRENT_STORE_SCHEMA_VERSION,
        }),
    }
}

fn read_schema_version(db: &Database) -> Result<Option<u32>, StoreError> {
    let read_txn = db
        .begin_read()
        .map_err(|e| StoreError::Database(e.to_string()))?;
    let table = match read_txn.open_table(SCHEMA_META_TABLE) {
        Ok(t) => t,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok(None),
        Err(e) => return Err(StoreError::Database(e.to_string())),
    };
    let Some(bytes) = table
        .get(SCHEMA_VERSION_KEY)
        .map_err(|e| StoreError::Database(e.to_string()))?
    else {
        return Ok(None);
    };
    let raw: [u8; 4] = bytes
        .value()
        .try_into()
        .map_err(|_| StoreError::Corruption("invalid schema_version byte length".into()))?;
    Ok(Some(u32::from_le_bytes(raw)))
}

fn validate_existing_payloads(db: &Database) -> Result<(), StoreError> {
    let read_txn = db
        .begin_read()
        .map_err(|e| StoreError::Database(e.to_string()))?;
    match read_txn.open_table(BOXES_TABLE) {
        Ok(boxes) => validate_workspace_state_entry(&boxes)?,
        Err(redb::TableError::TableDoesNotExist(_)) => {}
        Err(e) => return Err(StoreError::Corruption(format!("corrupt boxes table: {e}"))),
    }
    match read_txn.open_table(SNAPSHOTS_TABLE) {
        Ok(snaps) => validate_snapshots_entries(&snaps)?,
        Err(redb::TableError::TableDoesNotExist(_)) => {}
        Err(e) => {
            return Err(StoreError::Corruption(format!(
                "corrupt snapshots table: {e}"
            )));
        }
    }
    Ok(())
}

fn verify_tables_readable(db: &Database) -> Result<(), StoreError> {
    let read_txn = db
        .begin_read()
        .map_err(|e| StoreError::Database(e.to_string()))?;
    let boxes = read_txn
        .open_table(BOXES_TABLE)
        .map_err(|e| StoreError::Corruption(format!("missing boxes table: {e}")))?;
    let snaps = read_txn
        .open_table(SNAPSHOTS_TABLE)
        .map_err(|e| StoreError::Corruption(format!("missing snapshots table: {e}")))?;
    let _icons = read_txn
        .open_table(ICON_CACHE_INDEX_TABLE)
        .map_err(|e| StoreError::Corruption(format!("missing icon_cache_index table: {e}")))?;
    validate_workspace_state_entry(&boxes)?;
    validate_snapshots_entries(&snaps)
}

fn validate_workspace_state_entry(
    boxes: &redb::ReadOnlyTable<&str, &[u8]>,
) -> Result<(), StoreError> {
    if let Some(ws_bytes) = boxes
        .get(WORKSPACE_STATE_KEY)
        .map_err(|e| StoreError::Database(e.to_string()))?
    {
        let state: WorkspaceState = serde_json::from_slice(ws_bytes.value())
            .map_err(|e| StoreError::Corruption(format!("corrupt workspace_state JSON: {e}")))?;
        state
            .validate_invariants()
            .map_err(|e| StoreError::Corruption(format!("invalid workspace invariants: {e}")))?;
    }
    Ok(())
}

fn validate_snapshots_entries(snaps: &redb::ReadOnlyTable<u64, &[u8]>) -> Result<(), StoreError> {
    for entry in snaps
        .iter()
        .map_err(|e| StoreError::Database(e.to_string()))?
    {
        let (key, val) = entry.map_err(|e| StoreError::Database(e.to_string()))?;
        let record: SnapshotRecord = serde_json::from_slice(val.value()).map_err(|e| {
            StoreError::Corruption(format!("corrupt snapshot {} JSON: {e}", key.value()))
        })?;
        if record.id.0 != key.value() {
            return Err(StoreError::Corruption(format!(
                "snapshot key {} mismatches record id {}",
                key.value(),
                record.id.0
            )));
        }
        record.state.validate_invariants().map_err(|e| {
            StoreError::Corruption(format!("invalid snapshot {} invariants: {e}", key.value()))
        })?;
    }
    Ok(())
}

fn initialize_v1_schema(db: &Database) -> Result<(), StoreError> {
    let write_txn = db
        .begin_write()
        .map_err(|e| StoreError::Database(e.to_string()))?;
    {
        let mut meta = write_txn
            .open_table(SCHEMA_META_TABLE)
            .map_err(|e| StoreError::Database(e.to_string()))?;
        meta.insert(
            SCHEMA_VERSION_KEY,
            CURRENT_STORE_SCHEMA_VERSION.to_le_bytes().as_slice(),
        )
        .map_err(|e| StoreError::Database(e.to_string()))?;

        let mut boxes = write_txn
            .open_table(BOXES_TABLE)
            .map_err(|e| StoreError::Database(e.to_string()))?;
        let has_ws = boxes
            .get(WORKSPACE_STATE_KEY)
            .map_err(|e| StoreError::Database(e.to_string()))?
            .is_some();
        if !has_ws {
            let default_bytes = serde_json::to_vec(&WorkspaceState::default())
                .map_err(|e| StoreError::Serialization(e.to_string()))?;
            boxes
                .insert(WORKSPACE_STATE_KEY, default_bytes.as_slice())
                .map_err(|e| StoreError::Database(e.to_string()))?;
        }
        let _snaps = write_txn
            .open_table(SNAPSHOTS_TABLE)
            .map_err(|e| StoreError::Database(e.to_string()))?;
        let _icons = write_txn
            .open_table(ICON_CACHE_INDEX_TABLE)
            .map_err(|e| StoreError::Database(e.to_string()))?;
    }
    write_txn
        .commit()
        .map_err(|e| StoreError::Database(e.to_string()))
}

/// Atomically exports a consistent snapshot of `source_db` into `dest_path`.
pub(crate) fn export_database_backup(
    source_db: &Database,
    dest_path: &Path,
) -> Result<(), StoreError> {
    let tmp_path = temp_sibling_path(dest_path, "tmp");
    {
        let dest_db = open_redb_checked(&tmp_path, true)?;
        let read_txn = source_db
            .begin_read()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        let write_txn = dest_db
            .begin_write()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        copy_str_table(&read_txn, &write_txn, SCHEMA_META_TABLE)?;
        copy_str_table(&read_txn, &write_txn, BOXES_TABLE)?;
        copy_u64_table(&read_txn, &write_txn, SNAPSHOTS_TABLE)?;
        copy_str_table(&read_txn, &write_txn, ICON_CACHE_INDEX_TABLE)?;
        write_txn
            .commit()
            .map_err(|e| StoreError::Database(e.to_string()))?;
    }
    if let Err(err) = fs::rename(&tmp_path, dest_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(StoreError::Io(format!(
            "failed to replace '{}': {err}",
            dest_path.display()
        )));
    }
    Ok(())
}

fn copy_str_table(
    read_txn: &redb::ReadTransaction,
    write_txn: &redb::WriteTransaction,
    def: TableDefinition<'_, &str, &[u8]>,
) -> Result<(), StoreError> {
    let mut dst = write_txn
        .open_table(def)
        .map_err(|e| StoreError::Database(e.to_string()))?;
    let Ok(src) = read_txn.open_table(def) else {
        return Ok(());
    };
    let iter = src
        .iter()
        .map_err(|e| StoreError::Database(e.to_string()))?;
    for entry in iter {
        let (k, v) = entry.map_err(|e| StoreError::Database(e.to_string()))?;
        dst.insert(k.value(), v.value())
            .map_err(|e| StoreError::Database(e.to_string()))?;
    }
    Ok(())
}

fn copy_u64_table(
    read_txn: &redb::ReadTransaction,
    write_txn: &redb::WriteTransaction,
    def: TableDefinition<'_, u64, &[u8]>,
) -> Result<(), StoreError> {
    let mut dst = write_txn
        .open_table(def)
        .map_err(|e| StoreError::Database(e.to_string()))?;
    let Ok(src) = read_txn.open_table(def) else {
        return Ok(());
    };
    let iter = src
        .iter()
        .map_err(|e| StoreError::Database(e.to_string()))?;
    for entry in iter {
        let (k, v) = entry.map_err(|e| StoreError::Database(e.to_string()))?;
        dst.insert(k.value(), v.value())
            .map_err(|e| StoreError::Database(e.to_string()))?;
    }
    Ok(())
}

/// Returns the `.bak` last-known-good sibling path for `db_path`.
#[must_use]
pub fn backup_path(db_path: &Path) -> PathBuf {
    let name = db_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("deskr.redb");
    db_path.with_file_name(format!("{name}.bak"))
}

pub(crate) fn temp_sibling_path(target: &Path, tag: &str) -> PathBuf {
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("deskr.redb");
    let seq = STORE_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    target.with_file_name(format!("{name}.{tag}.{}.{seq}.{nanos}", std::process::id()))
}

pub(crate) fn write_workspace_tables(
    write_txn: &redb::WriteTransaction,
    state: &WorkspaceState,
) -> Result<(), StoreError> {
    let ws_bytes =
        serde_json::to_vec(state).map_err(|e| StoreError::Serialization(e.to_string()))?;
    let mut table = write_txn
        .open_table(BOXES_TABLE)
        .map_err(|e| StoreError::Database(e.to_string()))?;
    let existing_keys: Vec<String> = table
        .iter()
        .map_err(|e| StoreError::Database(e.to_string()))?
        .filter_map(|item| item.ok().map(|(k, _)| k.value().to_owned()))
        .collect();
    for key in existing_keys {
        if key.starts_with("box:") {
            table
                .remove(key.as_str())
                .map_err(|e| StoreError::Database(e.to_string()))?;
        }
    }
    table
        .insert(WORKSPACE_STATE_KEY, ws_bytes.as_slice())
        .map_err(|e| StoreError::Database(e.to_string()))?;
    for dbox in &state.boxes {
        let key = format!("box:{}", dbox.id.0);
        let box_bytes =
            serde_json::to_vec(dbox).map_err(|e| StoreError::Serialization(e.to_string()))?;
        table
            .insert(key.as_str(), box_bytes.as_slice())
            .map_err(|e| StoreError::Database(e.to_string()))?;
    }
    Ok(())
}
