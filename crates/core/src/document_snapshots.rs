//! Destructive and snapshot-managed transitions for [`DesktopDocument`].

use std::collections::BTreeSet;

use crate::document::DesktopDocument;
use crate::error::CoreError;
use crate::layout::MonitorTopologyKey;
use crate::model::{BoxId, ItemId, SnapshotId, validate_non_empty_name};
use crate::snapshot::{CleanupScope, DestructiveAction, SnapshotKind};
use crate::tabs::TabSource;

impl DesktopDocument {
    /// Creates a user-named snapshot of the current valid workspace state.
    pub fn create_named_snapshot(
        &mut self,
        name: &str,
        now_epoch_secs: u64,
    ) -> Result<SnapshotId, CoreError> {
        let valid_name = validate_non_empty_name(name)?;
        Ok(self.push_snapshot(SnapshotKind::Named { name: valid_name }, now_epoch_secs))
    }

    /// Records an automatic snapshot and deletes `box_id` and any orphaned items.
    pub fn delete_box(
        &mut self,
        box_id: BoxId,
        now_epoch_secs: u64,
    ) -> Result<SnapshotId, CoreError> {
        if !self.state.boxes.iter().any(|b| b.id == box_id) {
            return Err(CoreError::NotFound(format!("box {box_id:?}")));
        }
        let snap_id = self.push_auto_snapshot(DestructiveAction::DeleteBox, now_epoch_secs);
        self.state.boxes.retain(|b| b.id != box_id);
        self.state.default_layouts.remove(&box_id);
        for layout in self.state.topology_layouts.values_mut() {
            layout.remove(&box_id);
        }
        self.state.prune_unreferenced_items();
        Ok(snap_id)
    }

    /// Records an automatic snapshot and removes missing items matching `scope`.
    pub fn cleanup_missing(
        &mut self,
        scope: CleanupScope,
        now_epoch_secs: u64,
    ) -> Result<(SnapshotId, usize), CoreError> {
        match scope {
            CleanupScope::AllMissing => {}
            CleanupScope::Box(bid) => {
                if !self.state.boxes.iter().any(|b| b.id == bid) {
                    return Err(CoreError::NotFound(format!("box {bid:?}")));
                }
            }
            CleanupScope::Tab(tid) => {
                if !self
                    .state
                    .boxes
                    .iter()
                    .any(|b| b.tabs.iter().any(|t| t.id == tid))
                {
                    return Err(CoreError::NotFound(format!("tab {tid:?}")));
                }
            }
        }
        let snap_id = self.push_auto_snapshot(DestructiveAction::BulkCleanup, now_epoch_secs);
        let mut removed = 0usize;
        let items = &self.state.items;
        for dbox in &mut self.state.boxes {
            for tab in &mut dbox.tabs {
                let in_scope = match scope {
                    CleanupScope::AllMissing => true,
                    CleanupScope::Box(bid) => dbox.id == bid,
                    CleanupScope::Tab(tid) => tab.id == tid,
                };
                if in_scope {
                    let before = tab.item_ids.len();
                    tab.item_ids
                        .retain(|id| items.get(id).is_some_and(|i| !i.is_missing()));
                    removed += before.saturating_sub(tab.item_ids.len());
                }
            }
        }
        self.state.prune_unreferenced_items();
        Ok((snap_id, removed))
    }

    /// Records an automatic snapshot and resets rule-based tabs in `box_id` to `Manual`.
    pub fn reset_rules(
        &mut self,
        box_id: BoxId,
        now_epoch_secs: u64,
    ) -> Result<SnapshotId, CoreError> {
        let Some(pos) = self.state.boxes.iter().position(|b| b.id == box_id) else {
            return Err(CoreError::NotFound(format!("box {box_id:?}")));
        };
        let snap_id = self.push_auto_snapshot(DestructiveAction::ResetRules, now_epoch_secs);
        let mut manual_items: BTreeSet<ItemId> = self
            .state
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .filter(|t| matches!(t.source, TabSource::Manual))
            .flat_map(|t| t.item_ids.iter().copied())
            .collect();
        for tab in &mut self.state.boxes[pos].tabs {
            if matches!(tab.source, TabSource::RuleBased { .. }) {
                tab.source = TabSource::Manual;
                tab.item_ids.retain(|id| manual_items.insert(*id));
            }
        }
        Ok(snap_id)
    }

    /// Records an automatic snapshot and clears stored placements for `topology` (or all topologies).
    pub fn reset_layout(
        &mut self,
        topology: Option<&MonitorTopologyKey>,
        now_epoch_secs: u64,
    ) -> Result<SnapshotId, CoreError> {
        let snap_id = self.push_auto_snapshot(DestructiveAction::ResetLayout, now_epoch_secs);
        match topology {
            Some(key) => {
                self.state.topology_layouts.remove(key);
            }
            None => self.state.topology_layouts.clear(),
        }
        Ok(snap_id)
    }

    /// Captures a pre-restore auto-snapshot and deterministically restores `snapshot_id`.
    pub fn restore_snapshot(
        &mut self,
        snapshot_id: SnapshotId,
        now_epoch_secs: u64,
    ) -> Result<SnapshotId, CoreError> {
        let restored = self
            .snapshots
            .iter()
            .find(|s| s.id == snapshot_id)
            .map(|s| s.state.clone())
            .ok_or_else(|| CoreError::Snapshot(format!("unknown snapshot {snapshot_id:?}")))?;
        restored.validate_invariants()?;
        let guard_snap =
            self.push_auto_snapshot(DestructiveAction::RestoreSnapshot, now_epoch_secs);
        self.state = restored;
        Ok(guard_snap)
    }
}
