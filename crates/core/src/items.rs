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
///
/// Replaces `\` with `/`, collapses duplicate slashes, `.` segments, and `..` segments
/// (clamping at root prefixes `x:/`, `x:`, `//`, or `/`), strips trailing slashes, and lowercases.
#[must_use]
pub fn normalize_path_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let replaced: String = trimmed
        .chars()
        .map(|ch| if ch == '\\' { '/' } else { ch })
        .collect();
    let (prefix, rest) = split_root_prefix(&replaced);
    let rooted = !prefix.is_empty();
    let mut stack: Vec<String> = Vec::new();
    for seg in rest.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if let Some(last) = stack.last()
                && last != ".."
            {
                stack.pop();
            } else if !rooted {
                stack.push("..".to_owned());
            }
            continue;
        }
        stack.push(seg.to_lowercase());
    }
    if stack.is_empty() {
        if rooted {
            if prefix.starts_with("//") && prefix.len() > 2 {
                prefix.trim_end_matches('/').to_owned()
            } else {
                prefix
            }
        } else {
            ".".to_owned()
        }
    } else {
        format!("{prefix}{}", stack.join("/"))
    }
}

fn split_root_prefix(path: &str) -> (String, &str) {
    let bytes = path.as_bytes();
    if path.starts_with("///") {
        return ("/".to_owned(), path.trim_start_matches('/'));
    }
    if let Some(after_slashes) = path.strip_prefix("//") {
        return split_unc_prefix(after_slashes);
    }
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        if bytes.get(2) == Some(&b'/') {
            return (format!("{drive}:/"), &path[3..]);
        }
        return (format!("{drive}:"), &path[2..]);
    }
    if let Some(rest) = path.strip_prefix('/') {
        return ("/".to_owned(), rest);
    }
    (String::new(), path)
}

fn split_unc_prefix(after_slashes: &str) -> (String, &str) {
    if let Some(after_q) = after_slashes.strip_prefix("?/") {
        let trimmed_q = after_q.trim_start_matches('/');
        if trimmed_q
            .as_bytes()
            .get(..4)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"unc/"))
        {
            let after_unc = trimmed_q.get(4..).unwrap_or("").trim_start_matches('/');
            if let Some((server, after_server)) = after_unc.split_once('/') {
                let trimmed = after_server.trim_start_matches('/');
                let (share, rest) = match trimmed.split_once('/') {
                    Some((s, r)) => (s, r),
                    None => (trimmed, ""),
                };
                if !server.is_empty() && !share.is_empty() && share != "." && share != ".." {
                    return (
                        format!(
                            "//?/unc/{}/{}/",
                            server.to_lowercase(),
                            share.to_lowercase()
                        ),
                        rest,
                    );
                }
            }
            return ("//?/unc/".to_owned(), after_unc);
        }
    }
    if let Some((server, after_server)) = after_slashes.split_once('/') {
        let trimmed = after_server.trim_start_matches('/');
        let (share, rest) = match trimmed.split_once('/') {
            Some((s, r)) => (s, r),
            None => (trimmed, ""),
        };
        if !server.is_empty() && !share.is_empty() && share != "." && share != ".." {
            return (
                format!("//{}/{}/", server.to_lowercase(), share.to_lowercase()),
                rest,
            );
        }
    }
    ("//".to_owned(), after_slashes)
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
