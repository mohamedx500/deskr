//! Persistent storage of user-arranged `UnboxedDesktopOverlay` coordinates inside `redb`.

use std::collections::BTreeMap;

use redb::{ReadableDatabase, ReadableTable};

use crate::store::{RedbStore, StoreError};
use crate::store_migrations::BOXES_TABLE;

/// Key inside `BOXES_TABLE` storing `BTreeMap<identity_key, (screen_x, screen_y)>` as JSON.
pub const UNBOXED_POSITIONS_KEY: &str = "unboxed_positions_v1";

impl RedbStore {
    /// Loads persisted user-repositioned desktop icon coordinates (`identity_key -> (x, y)`).
    pub fn load_unboxed_positions(&self) -> Result<BTreeMap<String, (i32, i32)>, StoreError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        let table = match read_txn.open_table(BOXES_TABLE) {
            Ok(t) => t,
            Err(redb::TableError::TableDoesNotExist(_)) => return Ok(BTreeMap::new()),
            Err(e) => return Err(StoreError::Database(e.to_string())),
        };
        let Some(raw) = table
            .get(UNBOXED_POSITIONS_KEY)
            .map_err(|e| StoreError::Database(e.to_string()))?
        else {
            return Ok(BTreeMap::new());
        };
        serde_json::from_slice(raw.value()).map_err(|e| StoreError::Serialization(e.to_string()))
    }

    /// Atomically persists user-repositioned desktop icon coordinates inside `deskr.redb`.
    pub fn save_unboxed_positions(
        &self,
        positions: &BTreeMap<String, (i32, i32)>,
    ) -> Result<(), StoreError> {
        let bytes =
            serde_json::to_vec(positions).map_err(|e| StoreError::Serialization(e.to_string()))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        {
            let mut table = write_txn
                .open_table(BOXES_TABLE)
                .map_err(|e| StoreError::Database(e.to_string()))?;
            table
                .insert(UNBOXED_POSITIONS_KEY, bytes.as_slice())
                .map_err(|e| StoreError::Database(e.to_string()))?;
        }
        write_txn
            .commit()
            .map_err(|e| StoreError::Database(e.to_string()))
    }
}
