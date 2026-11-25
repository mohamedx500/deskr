//! Single-burst event coalescing state machine for [`WatcherCoalescer`](crate::watcher_coalescer::WatcherCoalescer).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use deskr_platform::WatchEvent;

use crate::watcher_coalescer_ops::{
    BurstOp, OpSlot, append_final_rename_on, chain_matching_rename_on, earliest_target_pos_on,
    finalize_removed_rename_at, finalize_removed_renames_targeting, merge_created_on,
    merge_modified_on, norm_key, remove_matching_created_on, remove_plain_path_on,
    rename_matching_created_on, retain_non_modified_on,
};

/// Stateful per-burst coalescer tracking transient creates and rename-then-remove aliases.
#[derive(Debug, Clone, Default)]
pub struct BurstCoalescer {
    ops: Vec<BurstOp>,
    transient_created: BTreeSet<String>,
}

impl BurstCoalescer {
    /// Returns `true` when no events are currently buffered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// Consumes the coalescer and returns the deduplicated causal event list.
    #[must_use]
    pub fn into_events(mut self) -> Vec<WatchEvent> {
        let mut i = 0;
        while i < self.ops.len() {
            if matches!(self.ops[i], BurstOp::RemovedRename { .. }) {
                if finalize_removed_rename_at(&mut self.ops, i) {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        self.ops
            .into_iter()
            .filter_map(|op| match op {
                BurstOp::Event(ev) => Some(ev),
                BurstOp::RemovedRename { .. } => None,
            })
            .collect()
    }

    /// Pushes one raw [`WatchEvent`] into the burst, collapsing transient sequences.
    pub fn push(&mut self, incoming: WatchEvent) {
        match incoming {
            WatchEvent::OverflowRescanRequired => {
                self.ops.clear();
                self.ops
                    .push(BurstOp::Event(WatchEvent::OverflowRescanRequired));
                self.transient_created.clear();
            }
            WatchEvent::Created(p) => self.push_created(p),
            WatchEvent::Modified(p) => merge_modified_on(&mut self.ops, p),
            WatchEvent::Removed(p) => self.push_removed(p),
            WatchEvent::Renamed { old_path, new_path } => self.push_renamed(old_path, new_path),
        }
    }

    fn push_created(&mut self, path: PathBuf) {
        let key = norm_key(&path);
        self.transient_created.remove(&key);
        finalize_removed_renames_targeting(&mut self.ops, &key);
        if let Some(pos) = self.ops.iter().position(
            |op| matches!(op, BurstOp::RemovedRename { old_path, .. } if norm_key(old_path) == key),
        ) {
            self.ops[pos] = BurstOp::Event(WatchEvent::Modified(path));
            return;
        }
        let _ = merge_created_on(&mut self.ops, path);
    }

    fn push_removed(&mut self, path: PathBuf) {
        let key = norm_key(&path);
        if remove_matching_created_on(&mut self.ops, &key) {
            self.transient_created.insert(key);
            return;
        }
        if let Some(pos) = self.ops.iter().rposition(|op| {
            matches!(op.event(), Some(WatchEvent::Renamed { new_path, .. }) if norm_key(new_path) == key)
        }) {
            if let Some(WatchEvent::Renamed { old_path, .. }) = self.ops[pos].event().cloned() {
                self.ops[pos] = BurstOp::RemovedRename {
                    old_path,
                    removed_target: path,
                };
            }
            return;
        }
        if self.ops.iter().any(
            |op| matches!(op, BurstOp::RemovedRename { removed_target, .. } if norm_key(removed_target) == key),
        ) {
            retain_non_modified_on(&mut self.ops, &key, 0);
            return;
        }
        remove_plain_path_on(&mut self.ops, path, &key);
    }

    fn push_renamed(&mut self, old_path: PathBuf, new_path: PathBuf) {
        let old_key = norm_key(&old_path);
        let new_key = norm_key(&new_path);
        if old_key != new_key {
            self.transient_created.remove(&new_key);
        }
        if rename_matching_created_on(&mut self.ops, &old_key, &new_path)
            || chain_matching_rename_on(&mut self.ops, &old_key, &new_key, &new_path)
        {
            if old_key != new_key {
                finalize_removed_renames_targeting(&mut self.ops, &new_key);
            }
            return;
        }
        if self.revive_removed_rename(&old_key, &new_path, &new_key) {
            return;
        }
        if self.transient_created.remove(&old_key) && old_key == new_key {
            let _ = merge_created_on(&mut self.ops, new_path);
            return;
        }
        finalize_removed_renames_targeting(&mut self.ops, &new_key);
        append_final_rename_on(&mut self.ops, old_path, old_key, new_path, new_key);
    }

    fn revive_removed_rename(&mut self, old_key: &str, new_path: &Path, new_key: &str) -> bool {
        let Some(pos) = self.ops.iter().rposition(|op| {
            matches!(op, BurstOp::RemovedRename { removed_target, .. } if norm_key(removed_target) == old_key)
        }) else {
            return false;
        };
        let BurstOp::RemovedRename { old_path, .. } = self.ops[pos].clone() else {
            return false;
        };
        if norm_key(&old_path) == new_key {
            self.ops.remove(pos);
            retain_non_modified_on(&mut self.ops, old_key, pos);
            merge_modified_on(&mut self.ops, new_path.to_path_buf());
        } else {
            self.ops[pos] = BurstOp::Event(WatchEvent::Renamed {
                old_path,
                new_path: new_path.to_path_buf(),
            });
            retain_non_modified_on(&mut self.ops, old_key, pos + 1);
            if old_key != new_key {
                finalize_removed_renames_targeting(&mut self.ops, new_key);
            }
        }
        true
    }
}

/// Public helper collapsing transient filesystem events within a single burst.
pub fn coalesce_single_event(out: &mut Vec<WatchEvent>, incoming: WatchEvent) {
    match incoming {
        WatchEvent::OverflowRescanRequired => {
            out.clear();
            out.push(WatchEvent::OverflowRescanRequired);
        }
        WatchEvent::Created(p) => {
            let _ = merge_created_on(out, p);
        }
        WatchEvent::Modified(p) => merge_modified_on(out, p),
        WatchEvent::Removed(p) => merge_removed(out, p),
        WatchEvent::Renamed { old_path, new_path } => merge_renamed(out, old_path, new_path),
    }
}

fn merge_removed(out: &mut Vec<WatchEvent>, path: PathBuf) {
    let key = norm_key(&path);
    if remove_matching_created_on(out, &key) || collapse_renamed_to_removed(out, &key) {
        return;
    }
    remove_plain_path_on(out, path, &key);
}

fn collapse_renamed_to_removed(out: &mut Vec<WatchEvent>, key: &str) -> bool {
    let Some(pos) = out.iter().rposition(
        |ev| matches!(ev, WatchEvent::Renamed { new_path, .. } if norm_key(new_path) == key),
    ) else {
        return false;
    };
    let WatchEvent::Renamed { old_path, .. } = out.remove(pos) else {
        return false;
    };
    let orig_key = norm_key(&old_path);
    if !out.iter().any(|ev| ev.is_removed_key(&orig_key)) {
        let insert_idx = earliest_target_pos_on(&out[..pos], &orig_key).unwrap_or(pos);
        out.insert(insert_idx, WatchEvent::Removed(old_path));
    }
    true
}

fn merge_renamed(out: &mut Vec<WatchEvent>, old_path: PathBuf, new_path: PathBuf) {
    let old_key = norm_key(&old_path);
    let new_key = norm_key(&new_path);
    if rename_matching_created_on(out, &old_key, &new_path)
        || chain_matching_rename_on(out, &old_key, &new_key, &new_path)
    {
        return;
    }
    append_final_rename_on(out, old_path, old_key, new_path, new_key);
}
