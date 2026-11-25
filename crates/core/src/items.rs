//! Item references, rename tracking (`FileId` + path fallback), and missing-item lifecycle.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::model::{IconSourceKey, ItemId};

/// Availability status of a tracked desktop or folder item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ItemAvailability {
    /// Item was observed on disk or in the shell namespace.
    #[default]
    Available,
    /// Item target is currently missing on disk (`prompt.md` §5.1).
    Missing {
        /// Unix epoch timestamp in seconds when the item was first marked missing.
        missing_since_epoch_secs: u64,
    },
}

/// Coarse item classification used for rules, sorting, and fallback display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ItemKind {
    /// Regular filesystem file.
    #[default]
    File,
    /// Filesystem directory or folder shortcut.
    Directory,
    /// `.lnk` / `.url` shortcut item.
    Shortcut,
    /// Executable application entry.
    Application,
    /// Virtual shell object or unclassified item.
    Other,
}

/// Sortable and rule-evaluable metadata cached for an item reference.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct ItemMetadata {
    /// File size in bytes (`0` for folders or virtual items).
    pub size_bytes: u64,
    /// Display or extension type string (e.g. `"png"`, `"lnk"`, `"folder"`).
    pub item_type: String,
    /// Creation timestamp (Unix epoch seconds).
    pub created_epoch_secs: u64,
    /// Last modification timestamp (Unix epoch seconds).
    pub modified_epoch_secs: u64,
    /// Timestamp when the item was added to a box tab (Unix epoch seconds).
    pub added_epoch_secs: u64,
    /// Observed activation/launch count.
    pub usage_count: u32,
}

/// Persistent reference to a filesystem or shell item stored in `WorkspaceState`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemRef {
    /// Unique stable domain identifier within the workspace.
    pub id: ItemId,
    /// Rename-resilient NTFS/ReFS `FileId` or canonical path fallback.
    pub source: IconSourceKey,
    /// Last observed full path or shell parsing name.
    pub path: String,
    /// User-visible label (cached so missing items remain identifiable).
    pub display_name: String,
    /// Coarse item kind.
    pub kind: ItemKind,
    /// Availability (`Available` vs `Missing`).
    pub availability: ItemAvailability,
    /// Cached metadata for sorting and rule matching.
    pub metadata: ItemMetadata,
    /// Explicit manual order index when `SortMode::None` is active.
    pub manual_order: u32,
}

impl ItemRef {
    /// Returns `true` if this item is currently marked [`ItemAvailability::Missing`].
    #[must_use]
    pub const fn is_missing(&self) -> bool {
        matches!(self.availability, ItemAvailability::Missing { .. })
    }
}

/// Fresh filesystem/shell observation used to reconcile or insert an [`ItemRef`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemObservation {
    /// Observed `FileId` or path source key.
    pub source: IconSourceKey,
    /// Observed full path.
    pub path: String,
    /// Observed display name.
    pub display_name: String,
    /// Observed item kind.
    pub kind: ItemKind,
    /// Observed metadata.
    pub metadata: ItemMetadata,
}

/// Normalizes a path string in pure Rust for case-insensitive fallback matching.
#[must_use]
pub fn normalize_path_key(raw: &str) -> String {
    let replaced: String = raw
        .trim()
        .chars()
        .map(|ch| if ch == '\\' { '/' } else { ch })
        .collect();
    let trimmed = trim_trailing_slashes(&replaced);
    trimmed.to_lowercase()
}

fn trim_trailing_slashes(path: &str) -> &str {
    let mut out = path;
    while out.len() > 1 && out.ends_with('/') {
        let bytes = out.as_bytes();
        if bytes.len() == 3 && bytes[1] == b':' {
            break;
        }
        out = &out[..out.len() - 1];
    }
    out
}

/// Matches `observed` against existing items by `FileId` first, then normalized path fallback.
///
/// Path fallback is restricted to entries where either the stored item or the incoming
/// observation uses [`IconSourceKey::Path`] so distinct [`IconSourceKey::FileId`] values never
/// clobber each other on case-insensitive path collisions.
pub fn reconcile_observed_item(
    items: &mut BTreeMap<ItemId, ItemRef>,
    observed: ItemObservation,
) -> Option<ItemId> {
    let matched_id = find_matching_item_id(items, &observed.source, &observed.path)?;
    if let Some(item) = items.get_mut(&matched_id) {
        apply_observation(item, observed);
    }
    Some(matched_id)
}

pub(crate) fn find_matching_item_id(
    items: &BTreeMap<ItemId, ItemRef>,
    source: &IconSourceKey,
    path: &str,
) -> Option<ItemId> {
    find_by_file_id(items, source).or_else(|| find_by_normalized_path(items, path, source))
}

fn find_by_file_id(items: &BTreeMap<ItemId, ItemRef>, source: &IconSourceKey) -> Option<ItemId> {
    if !matches!(source, IconSourceKey::FileId { .. }) {
        return None;
    }
    items
        .iter()
        .find(|(_, item)| &item.source == source)
        .map(|(&id, _)| id)
}

fn find_by_normalized_path(
    items: &BTreeMap<ItemId, ItemRef>,
    path: &str,
    observed_source: &IconSourceKey,
) -> Option<ItemId> {
    let target = normalize_path_key(path);
    if target.is_empty() {
        return None;
    }
    let observed_is_path = matches!(observed_source, IconSourceKey::Path(_));
    items
        .iter()
        .find(|(_, item)| {
            (observed_is_path || matches!(item.source, IconSourceKey::Path(_)))
                && normalize_path_key(&item.path) == target
        })
        .map(|(&id, _)| id)
}

fn apply_observation(item: &mut ItemRef, observed: ItemObservation) {
    let preserved_added = item.metadata.added_epoch_secs;
    let preserved_usage = item.metadata.usage_count;
    item.path = observed.path;
    item.display_name = observed.display_name;
    item.kind = observed.kind;
    item.availability = ItemAvailability::Available;
    item.metadata = observed.metadata;
    if item.metadata.added_epoch_secs == 0 {
        item.metadata.added_epoch_secs = preserved_added;
    }
    item.metadata.usage_count = item.metadata.usage_count.max(preserved_usage);
    if matches!(item.source, IconSourceKey::Path(_))
        && matches!(observed.source, IconSourceKey::FileId { .. })
    {
        item.source = observed.source;
    }
}

/// Marks an existing item as [`ItemAvailability::Missing`] if not already missing.
pub fn mark_missing(
    items: &mut BTreeMap<ItemId, ItemRef>,
    item_id: ItemId,
    now_epoch_secs: u64,
) -> Result<(), CoreError> {
    let item = items
        .get_mut(&item_id)
        .ok_or_else(|| CoreError::NotFound(format!("item {item_id:?}")))?;
    if !item.is_missing() {
        item.availability = ItemAvailability::Missing {
            missing_since_epoch_secs: now_epoch_secs,
        };
    }
    Ok(())
}

#[cfg(test)]
#[path = "items_tests.rs"]
mod tests;
