//! Zero-allocation in-box instant search filtering.

use std::collections::BTreeMap;

use crate::items::{ItemKind, ItemRef};
use crate::model::ItemId;
use crate::rules::item_extension;
use crate::sort::sorted_tab_items;
use crate::tabs::DesktopTab;

/// Reusable case-insensitive whitespace-tokenized instant filter (`prompt.md` §5.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstantFilter {
    raw_query: String,
    lower_buf: String,
    token_ranges: Vec<(usize, usize)>,
}

impl InstantFilter {
    /// Creates an empty filter matching all items.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the raw query string currently configured.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.raw_query
    }

    /// Returns `true` when no non-whitespace filter tokens are active.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.token_ranges.is_empty()
    }

    /// Replaces the active filter query, reusing internal string/vector buffers.
    pub fn set_query(&mut self, query: &str) {
        self.raw_query.clear();
        self.raw_query.push_str(query);
        self.lower_buf.clear();
        self.token_ranges.clear();

        for tok in query.split_whitespace() {
            let start = self.lower_buf.len();
            for ch in tok.chars() {
                for lc in ch.to_lowercase() {
                    self.lower_buf.push(lc);
                }
            }
            let end = self.lower_buf.len();
            if end > start {
                self.token_ranges.push((start, end));
            }
        }
    }

    /// Returns `true` if `item` matches every query token (zero heap allocations).
    #[must_use]
    pub fn matches_item(&self, item: &ItemRef) -> bool {
        if self.token_ranges.is_empty() {
            return true;
        }
        self.token_ranges.iter().all(|&(start, end)| {
            let tok = &self.lower_buf[start..end];
            token_matches_item(tok, item)
        })
    }

    /// Filters `candidate_ids` into `out`, reusing `out`'s existing allocation.
    pub fn filter_into(
        &self,
        candidate_ids: &[ItemId],
        items: &BTreeMap<ItemId, ItemRef>,
        out: &mut Vec<ItemId>,
    ) {
        out.clear();
        for &id in candidate_ids {
            if let Some(item) = items.get(&id)
                && self.matches_item(item)
            {
                out.push(id);
            }
        }
    }

    /// Sorts `tab` items per `tab.sort` and retains those matching the active filter in `out`.
    pub fn filter_tab_into(
        &self,
        tab: &DesktopTab,
        items: &BTreeMap<ItemId, ItemRef>,
        out: &mut Vec<ItemId>,
    ) {
        sorted_tab_items(tab, items, out);
        if !self.token_ranges.is_empty() {
            out.retain(|id| items.get(id).is_some_and(|item| self.matches_item(item)));
        }
    }
}

fn token_matches_item(tok_lower: &str, item: &ItemRef) -> bool {
    if contains_lower_ci(&item.display_name, tok_lower)
        || contains_lower_ci(&item.path, tok_lower)
        || contains_lower_ci(&item.metadata.item_type, tok_lower)
    {
        return true;
    }
    let ext_tok = tok_lower.strip_prefix('.').unwrap_or(tok_lower);
    if !ext_tok.is_empty() && item_extension(item).is_some_and(|ext| eq_lower_ci(ext, ext_tok)) {
        return true;
    }
    kind_matches_token(item.kind, tok_lower)
}

fn kind_matches_token(kind: ItemKind, tok_lower: &str) -> bool {
    match kind {
        ItemKind::Directory => matches!(tok_lower, "folder" | "directory" | "dir"),
        ItemKind::Shortcut => tok_lower == "shortcut",
        ItemKind::Application => matches!(tok_lower, "app" | "application" | "executable"),
        ItemKind::File => tok_lower == "file",
        ItemKind::Other => tok_lower == "other",
    }
}

fn eq_lower_ci(raw: &str, expected_lower: &str) -> bool {
    if expected_lower.is_ascii() {
        return raw.eq_ignore_ascii_case(expected_lower);
    }
    raw.chars()
        .flat_map(char::to_lowercase)
        .eq(expected_lower.chars())
}

fn contains_lower_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if needle_lower.is_ascii() {
        let nb = needle_lower.as_bytes();
        return haystack
            .as_bytes()
            .windows(nb.len())
            .any(|w| w.eq_ignore_ascii_case(nb));
    }
    haystack
        .char_indices()
        .any(|(idx, _)| starts_with_lower_ci(&haystack[idx..], needle_lower))
}

fn starts_with_lower_ci(haystack: &str, needle_lower: &str) -> bool {
    let mut h = haystack.chars().flat_map(char::to_lowercase);
    for nc in needle_lower.chars() {
        match h.next() {
            Some(hc) if hc == nc => {}
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
#[path = "filter_tests.rs"]
mod tests;
