//! Shared slot-abstraction and event-merging primitives for watcher burst coalescing.

use std::path::{Path, PathBuf};

use deskr_core::normalize_path_key;
use deskr_platform::WatchEvent;

#[derive(Debug, Clone)]
pub(crate) enum BurstOp {
    Event(WatchEvent),
    RemovedRename {
        old_path: PathBuf,
        removed_target: PathBuf,
    },
}

pub(crate) trait OpSlot: Sized {
    fn event(&self) -> Option<&WatchEvent>;
    fn event_mut(&mut self) -> Option<&mut WatchEvent>;
    fn wrap(ev: WatchEvent) -> Self;
    fn is_removed_key(&self, key: &str) -> bool;
}

impl OpSlot for WatchEvent {
    fn event(&self) -> Option<&WatchEvent> {
        Some(self)
    }

    fn event_mut(&mut self) -> Option<&mut WatchEvent> {
        Some(self)
    }

    fn wrap(ev: WatchEvent) -> Self {
        ev
    }

    fn is_removed_key(&self, key: &str) -> bool {
        matches!(self, WatchEvent::Removed(p) if norm_key(p) == key)
    }
}

impl OpSlot for BurstOp {
    fn event(&self) -> Option<&WatchEvent> {
        match self {
            Self::Event(ev) => Some(ev),
            Self::RemovedRename { .. } => None,
        }
    }

    fn event_mut(&mut self) -> Option<&mut WatchEvent> {
        match self {
            Self::Event(ev) => Some(ev),
            Self::RemovedRename { .. } => None,
        }
    }

    fn wrap(ev: WatchEvent) -> Self {
        Self::Event(ev)
    }

    fn is_removed_key(&self, key: &str) -> bool {
        match self {
            Self::Event(WatchEvent::Removed(p)) => norm_key(p) == key,
            Self::RemovedRename { old_path, .. } => norm_key(old_path) == key,
            _ => false,
        }
    }
}

pub(crate) fn norm_key(path: &Path) -> String {
    normalize_path_key(&path.to_string_lossy())
}

pub(crate) fn finalize_removed_renames_targeting(ops: &mut Vec<BurstOp>, target_key: &str) {
    let mut i = 0;
    while i < ops.len() {
        let is_match = matches!(
            &ops[i],
            BurstOp::RemovedRename { removed_target, .. } if norm_key(removed_target) == target_key
        );
        if is_match && !finalize_removed_rename_at(ops, i) {
            continue;
        }
        i += 1;
    }
}

pub(crate) fn finalize_removed_rename_at(ops: &mut Vec<BurstOp>, pos: usize) -> bool {
    let BurstOp::RemovedRename { old_path, .. } = ops.remove(pos) else {
        return false;
    };
    let orig_key = norm_key(&old_path);
    if !ops.iter().any(|op| op.is_removed_key(&orig_key)) {
        let insert_idx = earliest_target_pos_on(&ops[..pos], &orig_key).unwrap_or(pos);
        ops.insert(insert_idx, BurstOp::Event(WatchEvent::Removed(old_path)));
        return true;
    }
    false
}

pub(crate) fn retain_non_modified_on<T: OpSlot>(out: &mut Vec<T>, key: &str, start: usize) {
    let mut i = start;
    while i < out.len() {
        if matches!(out[i].event(), Some(WatchEvent::Modified(p)) if norm_key(p) == key) {
            out.remove(i);
        } else {
            i += 1;
        }
    }
}

pub(crate) fn merge_created_on<T: OpSlot>(out: &mut Vec<T>, path: PathBuf) -> bool {
    let key = norm_key(&path);
    if let Some(pos) = out
        .iter()
        .position(|slot| matches!(slot.event(), Some(WatchEvent::Removed(p)) if norm_key(p) == key))
    {
        out[pos] = T::wrap(WatchEvent::Modified(path));
        return true;
    }
    if !out.iter().any(|slot| {
        matches!(slot.event(), Some(WatchEvent::Created(p) | WatchEvent::Modified(p)) if norm_key(p) == key)
    }) {
        out.push(T::wrap(WatchEvent::Created(path)));
    }
    false
}

pub(crate) fn merge_modified_on<T: OpSlot>(out: &mut Vec<T>, path: PathBuf) {
    let key = norm_key(&path);
    for slot in out.iter_mut() {
        match slot.event_mut() {
            Some(WatchEvent::Created(p) | WatchEvent::Modified(p)) if norm_key(p) == key => {
                *p = path;
                return;
            }
            Some(WatchEvent::Renamed { new_path, .. }) if norm_key(new_path) == key => {
                *new_path = path;
                return;
            }
            _ => {}
        }
    }
    out.push(T::wrap(WatchEvent::Modified(path)));
}

pub(crate) fn remove_matching_created_on<T: OpSlot>(out: &mut Vec<T>, key: &str) -> bool {
    if let Some(pos) = out
        .iter()
        .position(|slot| matches!(slot.event(), Some(WatchEvent::Created(p)) if norm_key(p) == key))
    {
        out.remove(pos);
        return true;
    }
    false
}

pub(crate) fn earliest_target_pos_on<T: OpSlot>(slice: &[T], target_key: &str) -> Option<usize> {
    slice.iter().position(|slot| match slot.event() {
        Some(
            WatchEvent::Renamed { new_path, .. }
            | WatchEvent::Created(new_path)
            | WatchEvent::Modified(new_path),
        ) => norm_key(new_path) == target_key,
        _ => false,
    })
}

pub(crate) fn remove_plain_path_on<T: OpSlot>(out: &mut Vec<T>, path: PathBuf, key: &str) {
    retain_non_modified_on(out, key, 0);
    if !out.iter().any(|slot| slot.is_removed_key(key)) {
        out.push(T::wrap(WatchEvent::Removed(path)));
    }
}

pub(crate) fn rename_matching_created_on<T: OpSlot>(
    out: &mut [T],
    old_key: &str,
    new_path: &Path,
) -> bool {
    if let Some(pos) = out.iter().position(
        |slot| matches!(slot.event(), Some(WatchEvent::Created(p)) if norm_key(p) == old_key),
    ) {
        out[pos] = T::wrap(WatchEvent::Created(new_path.to_path_buf()));
        return true;
    }
    false
}

pub(crate) fn chain_matching_rename_on<T: OpSlot>(
    out: &mut Vec<T>,
    old_key: &str,
    new_key: &str,
    new_path: &Path,
) -> bool {
    let Some(pos) = out.iter().rposition(|slot| {
        matches!(slot.event(), Some(WatchEvent::Renamed { new_path: prev, .. }) if norm_key(prev) == old_key)
    }) else {
        return false;
    };
    let roundtrip = matches!(
        out[pos].event(),
        Some(WatchEvent::Renamed { old_path: orig, .. }) if norm_key(orig) == new_key
    );
    if roundtrip {
        out.remove(pos);
        merge_modified_on(out, new_path.to_path_buf());
        return true;
    }
    if let Some(WatchEvent::Renamed {
        new_path: prev_new, ..
    }) = out[pos].event_mut()
    {
        *prev_new = new_path.to_path_buf();
    }
    true
}

pub(crate) fn append_final_rename_on<T: OpSlot>(
    out: &mut Vec<T>,
    old_path: PathBuf,
    old_key: String,
    new_path: PathBuf,
    new_key: String,
) {
    out.retain(|slot| {
        !matches!(
            slot.event(),
            Some(WatchEvent::Modified(p) | WatchEvent::Removed(p)) if norm_key(p) == old_key
        )
    });
    if old_key == new_key {
        merge_modified_on(out, new_path);
    } else {
        out.push(T::wrap(WatchEvent::Renamed { old_path, new_path }));
    }
}
