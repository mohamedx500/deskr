//! Bounded `redb` synchronization for `icon_cache_index` during debounced flushes.

use std::collections::HashSet;

use redb::ReadableTable;

use crate::store::{IconCacheIndexEntry, RedbStore, StoreError};
use crate::store_migrations::ICON_CACHE_INDEX_TABLE;

impl RedbStore {
    /// Synchronizes `icon_cache_index` to `entries` capped at `max_entries` in one transaction.
    pub fn sync_icon_index_bounded(
        &self,
        entries: &[IconCacheIndexEntry],
        max_entries: usize,
    ) -> Result<(), StoreError> {
        let cap = max_entries.max(1);
        let bounded = &entries[..entries.len().min(cap)];
        let keep_keys: HashSet<&str> = bounded.iter().map(|e| e.key_id.as_str()).collect();

        let write_txn = self
            .begin_write_txn()
            .map_err(|e| StoreError::Database(e.to_string()))?;
        {
            let mut table = write_txn
                .open_table(ICON_CACHE_INDEX_TABLE)
                .map_err(|e| StoreError::Database(e.to_string()))?;
            let stale: Vec<String> = table
                .iter()
                .map_err(|e| StoreError::Database(e.to_string()))?
                .filter_map(|item| {
                    item.ok().and_then(|(k, _)| {
                        let key = k.value();
                        (!keep_keys.contains(key)).then(|| key.to_owned())
                    })
                })
                .collect();
            for old_key in stale {
                table
                    .remove(old_key.as_str())
                    .map_err(|e| StoreError::Database(e.to_string()))?;
            }
            for entry in bounded {
                let bytes = serde_json::to_vec(entry)
                    .map_err(|e| StoreError::Serialization(e.to_string()))?;
                table
                    .insert(entry.key_id.as_str(), bytes.as_slice())
                    .map_err(|e| StoreError::Database(e.to_string()))?;
            }
        }
        write_txn
            .commit()
            .map_err(|e| StoreError::Database(e.to_string()))
    }
}
