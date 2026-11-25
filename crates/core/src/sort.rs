//! Pure deterministic item sorting across all 9 [`SortMode`] variants.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::items::{ItemKind, ItemRef};
use crate::model::{ItemId, SortMode, TabSort};
use crate::rules::item_extension;
use crate::tabs::DesktopTab;

/// Compares two strings using case-insensitive natural numeric ordering.
///
/// Allocates zero heap memory and defines a strict total order.
#[must_use]
pub fn cmp_name_natural_ci(a: &str, b: &str) -> Ordering {
    cmp_natural_ci_pass(a, b).then_with(|| a.cmp(b))
}

fn cmp_natural_ci_pass(a: &str, b: &str) -> Ordering {
    let ba = a.as_bytes();
    let bb = b.as_bytes();
    let mut ia = 0usize;
    let mut ib = 0usize;

    while ia < ba.len() && ib < bb.len() {
        if ba[ia].is_ascii_digit() && bb[ib].is_ascii_digit() {
            let (end_a, sig_a) = scan_digit_run(ba, ia);
            let (end_b, sig_b) = scan_digit_run(bb, ib);
            let ord = sig_a.len().cmp(&sig_b.len()).then_with(|| sig_a.cmp(sig_b));
            if ord != Ordering::Equal {
                return ord;
            }
            ia = end_a;
            ib = end_b;
            continue;
        }
        let Some(ca) = a[ia..].chars().next() else {
            break;
        };
        let Some(cb) = b[ib..].chars().next() else {
            break;
        };
        let ord = cmp_char_ci(ca, cb);
        if ord != Ordering::Equal {
            return ord;
        }
        ia += ca.len_utf8();
        ib += cb.len_utf8();
    }

    (ba.len() - ia).cmp(&(bb.len() - ib))
}

fn scan_digit_run(bytes: &[u8], start: usize) -> (usize, &[u8]) {
    let mut end = start;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    let mut sig_start = start;
    while sig_start < end && bytes[sig_start] == b'0' {
        sig_start += 1;
    }
    (end, &bytes[sig_start..end])
}

fn cmp_char_ci(a: char, b: char) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
    } else {
        a.to_lowercase().cmp(b.to_lowercase())
    }
}

/// Returns the effective type label used by [`SortMode::ItemType`].
#[must_use]
pub fn effective_type_label(item: &ItemRef) -> &str {
    let explicit = item.metadata.item_type.trim();
    if !explicit.is_empty() {
        return explicit;
    }
    if let Some(ext) = item_extension(item) {
        return ext;
    }
    match item.kind {
        ItemKind::Directory => "folder",
        ItemKind::Shortcut => "shortcut",
        ItemKind::Application => "application",
        ItemKind::File => "file",
        ItemKind::Other => "other",
    }
}

/// Compares two [`ItemRef`] entries under `sort` with deterministic tie-breaking.
#[must_use]
pub fn compare_items(a: &ItemRef, b: &ItemRef, sort: TabSort) -> Ordering {
    if sort.mode == SortMode::ReverseOrder {
        let base = compare_items(
            a,
            b,
            TabSort {
                mode: SortMode::None,
                descending: false,
            },
        );
        return if sort.descending {
            base
        } else {
            base.reverse()
        };
    }

    let prim = match sort.mode {
        SortMode::None => a.manual_order.cmp(&b.manual_order),
        SortMode::Name => cmp_name_natural_ci(&a.display_name, &b.display_name),
        SortMode::Size => a.metadata.size_bytes.cmp(&b.metadata.size_bytes),
        SortMode::ItemType => cmp_name_natural_ci(effective_type_label(a), effective_type_label(b)),
        SortMode::DateCreated => a
            .metadata
            .created_epoch_secs
            .cmp(&b.metadata.created_epoch_secs),
        SortMode::DateModified => a
            .metadata
            .modified_epoch_secs
            .cmp(&b.metadata.modified_epoch_secs),
        SortMode::DateAdded => a
            .metadata
            .added_epoch_secs
            .cmp(&b.metadata.added_epoch_secs),
        SortMode::UsageFrequency => a.metadata.usage_count.cmp(&b.metadata.usage_count),
        SortMode::ReverseOrder => Ordering::Equal,
    };

    let directed = if sort.descending {
        prim.reverse()
    } else {
        prim
    };
    directed
        .then_with(|| cmp_name_natural_ci(&a.display_name, &b.display_name))
        .then_with(|| a.id.cmp(&b.id))
}

/// Sorts `ids` in place using `items` and `sort`, placing any unknown IDs last by ID.
pub fn sort_item_ids_in_place(
    ids: &mut [ItemId],
    items: &BTreeMap<ItemId, ItemRef>,
    sort: TabSort,
) {
    ids.sort_by(|id_a, id_b| match (items.get(id_a), items.get(id_b)) {
        (Some(a), Some(b)) => compare_items(a, b, sort),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => id_a.cmp(id_b),
    });
}

/// Populates `out` with `tab.item_ids` sorted according to `tab.sort`, reusing `out`'s allocation.
pub fn sorted_tab_items(
    tab: &DesktopTab,
    items: &BTreeMap<ItemId, ItemRef>,
    out: &mut Vec<ItemId>,
) {
    out.clear();
    out.extend_from_slice(&tab.item_ids);
    sort_item_ids_in_place(out, items, tab.sort);
}

#[cfg(test)]
#[path = "sort_tests.rs"]
mod tests;
