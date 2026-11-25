//! Portal snapshot synchronization and rule-based tab evaluation for [`DesktopDocument`].

use std::collections::{BTreeMap, BTreeSet};

use crate::document::DesktopDocument;
use crate::error::CoreError;
use crate::items::{
    ItemAvailability, ItemObservation, ItemRef, find_matching_item_id, reconcile_observed_item,
};
use crate::model::{ItemId, SortMode, TabId, TabSort};
use crate::rules::{RuleEvalContext, evaluate_tab_rules, matches_folder_portal};
use crate::sort::sort_item_ids_in_place;
use crate::tabs::{DesktopTab, RuleExpr, TabSource};

/// Summary of changes applied during a portal or rule-tab synchronization pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SyncReport {
    /// Number of items added to target tab(s).
    pub added: usize,
    /// Number of existing items whose metadata/path/availability changed.
    pub updated: usize,
    /// Number of items removed from target tab(s).
    pub removed: usize,
    /// `true` if workspace state was modified (callers may mark persistence dirty).
    pub changed: bool,
}

struct PortalTabConfig {
    root_path: String,
    recursive: bool,
    include_globs: Vec<String>,
    exclude_globs: Vec<String>,
    old_ids: Vec<ItemId>,
    sort: TabSort,
}

impl DesktopDocument {
    /// Removes `item_id` from `tab_id` and prunes any newly orphaned items without creating a snapshot.
    pub fn remove_tab_item_and_prune(
        &mut self,
        tab_id: TabId,
        item_id: ItemId,
    ) -> Result<bool, CoreError> {
        if !self.has_tab(tab_id) {
            return Err(CoreError::NotFound(format!("tab {tab_id:?}")));
        }
        let removed = self.remove_item_from_tab(tab_id, item_id);
        if removed {
            self.state.prune_unreferenced_items();
        }
        Ok(removed)
    }

    /// Reconciles a live [`TabSource::FolderPortal`] tab against `observations` without auto-snapshotting.
    pub fn apply_portal_snapshot(
        &mut self,
        tab_id: TabId,
        observations: Vec<ItemObservation>,
        now_epoch_secs: u64,
    ) -> Result<SyncReport, CoreError> {
        let cfg = self.portal_tab_config(tab_id)?;

        let mut next_ids = Vec::new();
        let mut seen = BTreeSet::new();
        let mut updated = 0usize;

        for obs in observations {
            if !matches_folder_portal(
                &cfg.root_path,
                cfg.recursive,
                &cfg.include_globs,
                &cfg.exclude_globs,
                &obs.path,
            ) {
                continue;
            }
            let (item_id, did_update) = self.upsert_observed_item(obs, now_epoch_secs);
            if did_update {
                updated += 1;
            }
            if seen.insert(item_id) {
                next_ids.push(item_id);
            }
        }

        if cfg.sort.mode != SortMode::None && cfg.sort.mode != SortMode::ReverseOrder {
            sort_item_ids_in_place(&mut next_ids, &self.state.items, cfg.sort);
        }

        let old_set: BTreeSet<ItemId> = cfg.old_ids.iter().copied().collect();
        let added = next_ids.iter().filter(|id| !old_set.contains(id)).count();
        let removed = cfg.old_ids.iter().filter(|id| !seen.contains(id)).count();
        let order_changed = cfg.old_ids != next_ids;

        if order_changed && let Some(tab) = self.find_tab_mut(tab_id) {
            tab.item_ids = next_ids;
        }
        self.state.prune_unreferenced_items();

        Ok(SyncReport {
            added,
            updated,
            removed,
            changed: order_changed || updated > 0 || added > 0 || removed > 0,
        })
    }

    /// Re-evaluates all [`TabSource::RuleBased`] tabs over non-portal-only workspace items.
    pub fn sync_rule_tabs(
        &mut self,
        fallback_inbox_tab: Option<TabId>,
        ctx: RuleEvalContext,
    ) -> Result<SyncReport, CoreError> {
        if let Some(tid) = fallback_inbox_tab {
            match self.tab_is_manual(tid) {
                Some(true) => {}
                Some(false) => {
                    return Err(CoreError::Validation {
                        field: "fallback_inbox_tab",
                        reason: "fallback inbox tab must have TabSource::Manual".to_owned(),
                    });
                }
                None => return Err(CoreError::NotFound(format!("tab {tid:?}"))),
            }
        }

        let (candidates, prev_rule_items) = self.collect_rule_sync_sets();
        let mut report = self.apply_rule_tabs_pass(&candidates, ctx);
        self.rescue_orphaned_rule_items(&prev_rule_items, fallback_inbox_tab, &mut report);
        self.state.prune_unreferenced_items();
        Ok(report)
    }

    fn portal_tab_config(&self, tab_id: TabId) -> Result<PortalTabConfig, CoreError> {
        let tab = self
            .state
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .find(|t| t.id == tab_id)
            .ok_or_else(|| CoreError::NotFound(format!("tab {tab_id:?}")))?;
        match &tab.source {
            TabSource::FolderPortal {
                root_path,
                recursive,
                include_globs,
                exclude_globs,
            } => Ok(PortalTabConfig {
                root_path: root_path.clone(),
                recursive: *recursive,
                include_globs: include_globs.clone(),
                exclude_globs: exclude_globs.clone(),
                old_ids: tab.item_ids.clone(),
                sort: tab.sort,
            }),
            _ => Err(CoreError::Validation {
                field: "tab.source",
                reason: "apply_portal_snapshot requires TabSource::FolderPortal".to_owned(),
            }),
        }
    }

    fn upsert_observed_item(
        &mut self,
        obs: ItemObservation,
        now_epoch_secs: u64,
    ) -> (ItemId, bool) {
        if let Some(existing_id) = find_matching_item_id(&self.state.items, &obs.source, &obs.path)
        {
            let before = self.state.items.get(&existing_id).cloned();
            reconcile_observed_item(&mut self.state.items, obs);
            let after = self.state.items.get(&existing_id);
            let changed = before.as_ref() != after;
            return (existing_id, changed);
        }
        let id = self.insert_new_item_for_routing(obs, now_epoch_secs);
        (id, true)
    }

    pub(crate) fn insert_new_item_for_routing(
        &mut self,
        obs: ItemObservation,
        now_epoch_secs: u64,
    ) -> ItemId {
        let item_id = ItemId(self.state.next_item_id);
        self.state.next_item_id = self.state.next_item_id.saturating_add(1);
        let mut metadata = obs.metadata;
        if metadata.added_epoch_secs == 0 {
            metadata.added_epoch_secs = now_epoch_secs;
        }
        self.state.items.insert(
            item_id,
            ItemRef {
                id: item_id,
                source: obs.source,
                path: obs.path,
                display_name: obs.display_name,
                kind: obs.kind,
                availability: ItemAvailability::Available,
                metadata,
                manual_order: 0,
            },
        );
        item_id
    }

    fn collect_rule_sync_sets(&self) -> (BTreeSet<ItemId>, BTreeSet<ItemId>) {
        let mut candidates = BTreeSet::new();
        let mut prev_rule = BTreeSet::new();
        for tab in self.state.boxes.iter().flat_map(|b| b.tabs.iter()) {
            match tab.source {
                TabSource::Manual => candidates.extend(tab.item_ids.iter().copied()),
                TabSource::RuleBased { .. } => {
                    candidates.extend(tab.item_ids.iter().copied());
                    prev_rule.extend(tab.item_ids.iter().copied());
                }
                TabSource::FolderPortal { .. } => {}
            }
        }
        (candidates, prev_rule)
    }

    fn apply_rule_tabs_pass(
        &mut self,
        candidates: &BTreeSet<ItemId>,
        ctx: RuleEvalContext,
    ) -> SyncReport {
        let mut report = SyncReport::default();
        let items = &self.state.items;
        for dbox in &mut self.state.boxes {
            for tab in &mut dbox.tabs {
                let TabSource::RuleBased { rules, match_all } = &tab.source else {
                    continue;
                };
                let mut next_ids =
                    build_next_rule_ids(tab, candidates, items, rules, *match_all, ctx);
                if tab.sort.mode != SortMode::None && tab.sort.mode != SortMode::ReverseOrder {
                    sort_item_ids_in_place(&mut next_ids, items, tab.sort);
                }
                if next_ids != tab.item_ids {
                    let old_set: BTreeSet<ItemId> = tab.item_ids.iter().copied().collect();
                    let next_set: BTreeSet<ItemId> = next_ids.iter().copied().collect();
                    report.added += next_ids.iter().filter(|id| !old_set.contains(id)).count();
                    report.removed += tab
                        .item_ids
                        .iter()
                        .filter(|id| !next_set.contains(id))
                        .count();
                    report.changed = true;
                    tab.item_ids = next_ids;
                }
            }
        }
        report
    }

    fn rescue_orphaned_rule_items(
        &mut self,
        prev_rule_items: &BTreeSet<ItemId>,
        fallback_inbox_tab: Option<TabId>,
        report: &mut SyncReport,
    ) {
        let Some(inbox_tid) = fallback_inbox_tab else {
            return;
        };
        let still_referenced: BTreeSet<ItemId> = self
            .state
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .flat_map(|t| t.item_ids.iter().copied())
            .collect();
        for &id in prev_rule_items {
            if !still_referenced.contains(&id) {
                self.push_item_to_tab(inbox_tid, id);
                report.changed = true;
            }
        }
    }

    pub(crate) fn find_tab_mut(&mut self, tab_id: TabId) -> Option<&mut DesktopTab> {
        self.state
            .boxes
            .iter_mut()
            .flat_map(|b| b.tabs.iter_mut())
            .find(|t| t.id == tab_id)
    }

    /// Re-sorts `tab_id` in place when an active sort mode (`!= None` and `!= ReverseOrder`) is set.
    ///
    /// Returns `true` if `tab.item_ids` changed order.
    pub fn sort_tab_if_needed(&mut self, tab_id: TabId) -> bool {
        let items = &self.state.items;
        let Some(tab) = self
            .state
            .boxes
            .iter_mut()
            .flat_map(|b| b.tabs.iter_mut())
            .find(|t| t.id == tab_id)
        else {
            return false;
        };
        if tab.sort.mode == SortMode::None || tab.sort.mode == SortMode::ReverseOrder {
            return false;
        }
        let before = tab.item_ids.clone();
        sort_item_ids_in_place(&mut tab.item_ids, items, tab.sort);
        tab.item_ids != before
    }
}

fn build_next_rule_ids(
    tab: &DesktopTab,
    candidates: &BTreeSet<ItemId>,
    items: &BTreeMap<ItemId, ItemRef>,
    rules: &[RuleExpr],
    match_all: bool,
    ctx: RuleEvalContext,
) -> Vec<ItemId> {
    let mut next_ids = Vec::new();
    let mut seen = BTreeSet::new();
    for &id in &tab.item_ids {
        if candidates.contains(&id)
            && items
                .get(&id)
                .is_some_and(|item| evaluate_tab_rules(rules, match_all, item, ctx))
            && seen.insert(id)
        {
            next_ids.push(id);
        }
    }
    for &id in candidates {
        if !seen.contains(&id)
            && items
                .get(&id)
                .is_some_and(|item| evaluate_tab_rules(rules, match_all, item, ctx))
            && seen.insert(id)
        {
            next_ids.push(id);
        }
    }
    next_ids
}

#[cfg(test)]
#[path = "document_sync_tests.rs"]
mod tests;
