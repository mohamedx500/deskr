//! Pure-Rust embedded `redb` store with bounded cache, `.bak` LKG recovery, and migrations.

use std::fs;
use std::path::{Path, PathBuf};

use deskr_core::{CoreError, DesktopDocument, IconSourceKey, SnapshotRecord, WorkspaceState};
use redb::{Database, ReadableDatabase, ReadableTable};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::store_migrations::{
    BOXES_TABLE, ICON_CACHE_INDEX_TABLE, SNAPSHOTS_TABLE, WORKSPACE_STATE_KEY, backup_path,
    ensure_migrated, export_database_backup, open_redb_checked, temp_sibling_path,
    write_workspace_tables,
};

/// Errors returned by [`RedbStore`] and [`crate::persistence::DebouncedPersistence`].
#[derive(Debug, Error, PartialEq, Eq)]
pub enum StoreError {
    /// Underlying `redb` engine failure.
    #[error("store database error: {0}")]
    Database(String),
    /// Filesystem I/O failure.
    #[error("store i/o error: {0}")]
    Io(String),
    /// Record serialization or deserialization failure.
    #[error("store serialization error: {0}")]
    Serialization(String),
    /// Domain invariant validation failure.
    #[error("store domain error: {0}")]
    Domain(#[from] CoreError),
    /// Database corruption detected during open or verification.
    #[error("store corruption detected: {0}")]
    Corruption(String),
    /// Unsupported future schema version found in `schema_meta`.
    #[error("unsupported store schema_version {found} (expected {expected})")]
    UnsupportedSchemaVersion {
        /// Version discovered on disk.
        found: u32,
        /// Version supported by this build.
        expected: u32,
    },
    /// Primary store was corrupt and no valid `.bak` existed.
    #[error("corrupt store quarantined to '{quarantined_primary}' with no valid backup")]
    CorruptNoBackup {
        /// Path where the corrupt primary file was quarantined.
        quarantined_primary: PathBuf,
    },
}

/// On-disk index entry stored in `icon_cache_index`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconCacheIndexEntry {
    /// Canonical cache key identifier.
    pub key_id: String,
    /// Rename-resilient file identity or path fallback.
    pub source: IconSourceKey,
    /// Quantized physical pixel edge size.
    pub target_px: u32,
    /// Extraction mode tag (`0` = IconOrThumbnail, `1` = IconOnly, `2` = ThumbnailOnly).
    pub kind_tag: u8,
    /// Encoded or decoded blob byte length.
    pub byte_len: usize,
    /// Last access timestamp in Unix epoch seconds.
    pub last_used_epoch_secs: u64,
    /// File size + mtime stamp for staleness detection.
    pub content_stamp: Option<(u64, u64)>,
}

/// Outcome reported when opening [`RedbStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreOpenOutcome {
    /// Opened primary store cleanly (or created a new store).
    Opened,
    /// Primary store was missing or corrupt/truncated, quarantined (if present), and restored from `.bak`.
    RecoveredFromBackup {
        /// Path where the corrupt primary store was moved (empty if primary was missing).
        quarantined_primary: PathBuf,
    },
}

/// Embedded `redb` store owning `schema_meta`, `boxes`, `snapshots`, and `icon_cache_index`.
pub struct RedbStore {
    path: PathBuf,
    pub(crate) db: Database,
    outcome: StoreOpenOutcome,
}

impl RedbStore {
    /// Opens or initializes `deskr.redb`, running integrity checks, migrations, and `.bak` recovery.
    pub fn open_or_create(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let db_path = path.as_ref().to_path_buf();
        ensure_parent_dir(&db_path)?;
        if !db_path.exists() {
            let bak = backup_path(&db_path);
            if bak.is_file() {
                return recover_missing_primary(&db_path, &bak);
            }
            let db = open_redb_checked(&db_path, true)?;
            ensure_migrated(&db, &db_path)?;
            return Ok(Self {
                path: db_path,
                db,
                outcome: StoreOpenOutcome::Opened,
            });
        }
        match try_open_existing(&db_path) {
            Ok(db) => Ok(Self {
                path: db_path,
                db,
                outcome: StoreOpenOutcome::Opened,
            }),
            Err(StoreError::UnsupportedSchemaVersion { found, expected }) => {
                Err(StoreError::UnsupportedSchemaVersion { found, expected })
            }
            Err(_) => recover_from_backup(&db_path),
        }
    }

    /// Returns how the store was opened (clean vs recovered from `.bak`).
    #[must_use]
    pub const fn open_outcome(&self) -> &StoreOpenOutcome {
        &self.outcome
    }

    /// Returns the path of the primary `.redb` file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the sibling `.bak` LKG path.
    #[must_use]
    pub fn backup_file_path(&self) -> PathBuf {
        backup_path(&self.path)
    }

    /// Saves a validated [`WorkspaceState`] atomically and updates the `.bak` LKG snapshot.
    pub fn save_workspace_state(&self, state: &WorkspaceState) -> Result<(), StoreError> {
        state.validate_invariants()?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        write_workspace_tables(&write_txn, state)?;
        write_txn
            .commit()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        self.checkpoint_backup()
    }

    /// Loads and validates the stored [`WorkspaceState`].
    pub fn load_workspace_state(&self) -> Result<WorkspaceState, StoreError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        read_workspace_state_from_txn(&read_txn)
    }

    /// Saves both [`DesktopDocument::state`] and [`DesktopDocument::snapshots`] in one transaction.
    pub fn save_document(&self, doc: &DesktopDocument) -> Result<(), StoreError> {
        doc.state().validate_invariants()?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        write_workspace_tables(&write_txn, doc.state())?;
        {
            let mut snaps = write_txn
                .open_table(SNAPSHOTS_TABLE)
                .map_err(|e| StoreError::Database(e.to_string()))?;
            let existing: Vec<u64> = snaps
                .iter()
                .map_err(|e| StoreError::Database(e.to_string()))?
                .filter_map(|item| item.ok().map(|(k, _)| k.value()))
                .collect();
            for old_id in existing {
                snaps
                    .remove(old_id)
                    .map_err(|e| StoreError::Database(e.to_string()))?;
            }
            for record in doc.snapshots() {
                let bytes = serde_json::to_vec(record)
                    .map_err(|e| StoreError::Serialization(e.to_string()))?;
                snaps
                    .insert(record.id.0, bytes.as_slice())
                    .map_err(|e| StoreError::Database(e.to_string()))?;
            }
        }
        write_txn
            .commit()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        self.checkpoint_backup()
    }

    /// Loads the full [`DesktopDocument`] (workspace state + retained snapshots) in one MVCC read.
    pub fn load_document(&self, max_auto_snapshots: usize) -> Result<DesktopDocument, StoreError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        let state = read_workspace_state_from_txn(&read_txn)?;
        let table = read_txn
            .open_table(SNAPSHOTS_TABLE)
            .map_err(|e| StoreError::Database(e.to_string()))?;
        let mut snapshots = Vec::new();
        for entry in table
            .iter()
            .map_err(|e| StoreError::Database(e.to_string()))?
        {
            let (_, val) = entry.map_err(|e| StoreError::Database(e.to_string()))?;
            let record: SnapshotRecord = serde_json::from_slice(val.value())
                .map_err(|e| StoreError::Serialization(e.to_string()))?;
            snapshots.push(record);
        }
        Ok(DesktopDocument::from_parts(
            state,
            snapshots,
            max_auto_snapshots,
        )?)
    }

    /// Inserts or updates an [`IconCacheIndexEntry`] inside `icon_cache_index`.
    pub fn upsert_icon_index(&self, entry: &IconCacheIndexEntry) -> Result<(), StoreError> {
        let bytes =
            serde_json::to_vec(entry).map_err(|e| StoreError::Serialization(e.to_string()))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        {
            let mut table = write_txn
                .open_table(ICON_CACHE_INDEX_TABLE)
                .map_err(|e| StoreError::Database(e.to_string()))?;
            table
                .insert(entry.key_id.as_str(), bytes.as_slice())
                .map_err(|e| StoreError::Database(e.to_string()))?;
        }
        write_txn
            .commit()
            .map_err(|e| StoreError::Database(e.to_string()))
    }

    /// Lists all entries currently indexed in `icon_cache_index`.
    pub fn list_icon_index(&self) -> Result<Vec<IconCacheIndexEntry>, StoreError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        let table = read_txn
            .open_table(ICON_CACHE_INDEX_TABLE)
            .map_err(|e| StoreError::Database(e.to_string()))?;
        let mut out = Vec::new();
        for item in table
            .iter()
            .map_err(|e| StoreError::Database(e.to_string()))?
        {
            let (_, val) = item.map_err(|e| StoreError::Database(e.to_string()))?;
            let entry: IconCacheIndexEntry = serde_json::from_slice(val.value())
                .map_err(|e| StoreError::Serialization(e.to_string()))?;
            out.push(entry);
        }
        Ok(out)
    }

    /// Removes an entry from `icon_cache_index` by `key_id`.
    pub fn remove_icon_index(&self, key_id: &str) -> Result<bool, StoreError> {
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        let existed = {
            let mut table = write_txn
                .open_table(ICON_CACHE_INDEX_TABLE)
                .map_err(|e| StoreError::Database(e.to_string()))?;
            table
                .remove(key_id)
                .map_err(|e| StoreError::Database(e.to_string()))?
                .is_some()
        };
        write_txn
            .commit()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        Ok(existed)
    }

    /// Writes a consistent last-known-good `.bak` sibling file.
    pub fn checkpoint_backup(&self) -> Result<(), StoreError> {
        export_database_backup(&self.db, &backup_path(&self.path))
    }

    pub(crate) fn begin_write_txn(&self) -> Result<redb::WriteTransaction, redb::TransactionError> {
        self.db.begin_write()
    }
}

fn read_workspace_state_from_txn(
    read_txn: &redb::ReadTransaction,
) -> Result<WorkspaceState, StoreError> {
    let boxes = read_txn
        .open_table(BOXES_TABLE)
        .map_err(|e| StoreError::Database(e.to_string()))?;
    let Some(bytes) = boxes
        .get(WORKSPACE_STATE_KEY)
        .map_err(|e| StoreError::Database(e.to_string()))?
    else {
        return Ok(WorkspaceState::default());
    };
    let state: WorkspaceState = serde_json::from_slice(bytes.value())
        .map_err(|e| StoreError::Serialization(e.to_string()))?;
    state.validate_invariants()?;
    Ok(state)
}

fn try_open_existing(db_path: &Path) -> Result<Database, StoreError> {
    let len = fs::metadata(db_path)
        .map_err(|e| StoreError::Io(e.to_string()))?
        .len();
    if len == 0 {
        return Err(StoreError::Corruption("empty database file".into()));
    }
    let db = open_redb_checked(db_path, false)?;
    ensure_migrated(&db, db_path)?;
    Ok(db)
}

fn recover_missing_primary(db_path: &Path, bak: &Path) -> Result<RedbStore, StoreError> {
    let bak_db = match try_open_existing(bak) {
        Ok(db) => db,
        Err(StoreError::UnsupportedSchemaVersion { found, expected }) => {
            return Err(StoreError::UnsupportedSchemaVersion { found, expected });
        }
        Err(_) => {
            let quarantined = quarantine_file(bak)?;
            return Err(StoreError::CorruptNoBackup {
                quarantined_primary: quarantined,
            });
        }
    };
    export_database_backup(&bak_db, db_path)?;
    drop(bak_db);
    let primary_db = try_open_existing(db_path)?;
    Ok(RedbStore {
        path: db_path.to_path_buf(),
        db: primary_db,
        outcome: StoreOpenOutcome::RecoveredFromBackup {
            quarantined_primary: PathBuf::new(),
        },
    })
}

fn recover_from_backup(db_path: &Path) -> Result<RedbStore, StoreError> {
    let quarantined = quarantine_file(db_path)?;
    let bak = backup_path(db_path);
    if !bak.is_file() {
        return Err(StoreError::CorruptNoBackup {
            quarantined_primary: quarantined,
        });
    }
    let bak_db = try_open_existing(&bak).map_err(|_| StoreError::CorruptNoBackup {
        quarantined_primary: quarantined.clone(),
    })?;
    export_database_backup(&bak_db, db_path)?;
    drop(bak_db);
    let primary_db = try_open_existing(db_path)?;
    Ok(RedbStore {
        path: db_path.to_path_buf(),
        db: primary_db,
        outcome: StoreOpenOutcome::RecoveredFromBackup {
            quarantined_primary: quarantined,
        },
    })
}

fn quarantine_file(path: &Path) -> Result<PathBuf, StoreError> {
    let dest = temp_sibling_path(path, "corrupt");
    fs::rename(path, &dest).map_err(|e| {
        StoreError::Io(format!(
            "failed to quarantine corrupt store '{}': {e}",
            path.display()
        ))
    })?;
    Ok(dest)
}

fn ensure_parent_dir(path: &Path) -> Result<(), StoreError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| {
            StoreError::Io(format!(
                "failed to create store directory '{}': {e}",
                parent.display()
            ))
        })?;
    }
    Ok(())
}
