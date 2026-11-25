//! Feature coordination for desktop/portal tab sources, inbox routing, and instant filtering.

use std::collections::BTreeSet;
use std::time::Duration;

use deskr_core::config::BoxesConfig;
use deskr_core::{
    BoxPlacement, DesktopDocument, InstantFilter, ItemAvailability, ItemId, ItemObservation,
    RouteOutcome, RuleEvalContext, SyncReport, TabId, TabSource, normalize_path_key,
};

use crate::FeatureError;
use crate::persistence::DebouncedPersistence;

/// Identifies whether a desktop observation came from the User Desktop or Public Desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DesktopOrigin {
    /// Current user's desktop (`FOLDERID_Desktop`).
    UserDesktop,
    /// Shared Public Desktop (`FOLDERID_PublicDesktop`).
    PublicDesktop,
}

/// Coordinates [`DesktopDocument`], [`DebouncedPersistence`], and reusable [`InstantFilter`] queries.
#[derive(Debug, Default)]
pub struct TabSourceCoordinator {
    filter: InstantFilter,
    visible_buf: Vec<ItemId>,
}

impl TabSourceCoordinator {
    /// Creates a new coordinator with empty reusable filter buffers.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Routes one desktop observation (respecting `config.route_public_desktop`) and marks dirty on change.
    #[allow(clippy::too_many_arguments)]
    pub fn ingest_desktop_observation(
        &mut self,
        origin: DesktopOrigin,
        obs: ItemObservation,
        doc: &mut DesktopDocument,
        persistence: &mut DebouncedPersistence,
        config: &BoxesConfig,
        default_inbox_placement: BoxPlacement,
        now: Duration,
        now_epoch_secs: u64,
    ) -> Result<Option<RouteOutcome>, FeatureError> {
        if origin == DesktopOrigin::PublicDesktop && !config.route_public_desktop {
            return Ok(None);
        }
        let outcome = doc.route_desktop_observation(
            obs,
            &config.inbox_box_name,
            default_inbox_placement,
            RuleEvalContext { now_epoch_secs },
        )?;
        if outcome.changed {
            persistence.mark_dirty(now);
        }
        Ok(Some(outcome))
    }

    /// Reconciles full User + Public Desktop snapshots and marks missing any vanished desktop items.
    #[allow(clippy::too_many_arguments)]
    pub fn reconcile_desktop_snapshot(
        &mut self,
        user_obs: Vec<ItemObservation>,
        public_obs: Vec<ItemObservation>,
        desktop_roots: &[String],
        doc: &mut DesktopDocument,
        persistence: &mut DebouncedPersistence,
        config: &BoxesConfig,
        default_inbox_placement: BoxPlacement,
        now: Duration,
        now_epoch_secs: u64,
    ) -> Result<usize, FeatureError> {
        let mut seen = BTreeSet::new();
        let mut changed = false;
        let ctx = RuleEvalContext { now_epoch_secs };

        let all_obs = user_obs.into_iter().chain(
            public_obs
                .into_iter()
                .filter(|_| config.route_public_desktop),
        );
        for obs in all_obs {
            let outcome = doc.route_desktop_observation(
                obs,
                &config.inbox_box_name,
                default_inbox_placement.clone(),
                ctx,
            )?;
            seen.insert(outcome.item_id);
            if outcome.changed {
                changed = true;
            }
        }

        let missing_candidates = collect_missing_desktop_items(doc, desktop_roots, &seen);
        let marked_missing = missing_candidates.len();
        for id in missing_candidates {
            doc.mark_item_missing(id, now_epoch_secs)?;
            changed = true;
        }
        if changed {
            persistence.mark_dirty(now);
        }
        Ok(marked_missing)
    }

    /// Reconciles a [`TabSource::FolderPortal`] tab and marks persistence dirty ONLY if state changed.
    pub fn apply_portal_snapshot(
        &mut self,
        tab_id: TabId,
        observations: Vec<ItemObservation>,
        doc: &mut DesktopDocument,
        persistence: &mut DebouncedPersistence,
        now: Duration,
        now_epoch_secs: u64,
    ) -> Result<SyncReport, FeatureError> {
        let report = doc.apply_portal_snapshot(tab_id, observations, now_epoch_secs)?;
        if report.changed {
            persistence.mark_dirty(now);
        }
        Ok(report)
    }

    /// Updates the active instant filter query and returns sorted matching [`ItemId`]s for `tab_id`.
    pub fn query_visible_items(
        &mut self,
        doc: &DesktopDocument,
        tab_id: TabId,
        query: &str,
    ) -> &[ItemId] {
        self.filter.set_query(query);
        let tab = doc
            .state()
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .find(|t| t.id == tab_id);
        match tab {
            Some(t) => self
                .filter
                .filter_tab_into(t, &doc.state().items, &mut self.visible_buf),
            None => self.visible_buf.clear(),
        }
        &self.visible_buf
    }
}

fn collect_missing_desktop_items(
    doc: &DesktopDocument,
    desktop_roots: &[String],
    seen: &BTreeSet<ItemId>,
) -> Vec<ItemId> {
    let norm_roots: Vec<String> = desktop_roots
        .iter()
        .map(|r| normalize_path_key(r))
        .collect();
    doc.state()
        .items
        .iter()
        .filter(|(id, item)| {
            !seen.contains(id)
                && matches!(item.availability, ItemAvailability::Available)
                && is_under_any_root(&item.path, &norm_roots)
                && !is_portal_only_item(doc, **id)
        })
        .map(|(&id, _)| id)
        .collect()
}

fn is_under_any_root(item_path: &str, norm_roots: &[String]) -> bool {
    let norm = normalize_path_key(item_path);
    norm_roots.iter().any(|root| {
        if root.is_empty() {
            return false;
        }
        if root.ends_with('/') {
            norm.starts_with(root)
        } else {
            norm.strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('/'))
        }
    })
}

fn is_portal_only_item(doc: &DesktopDocument, item_id: ItemId) -> bool {
    let mut in_portal = false;
    let mut in_non_portal = false;
    for tab in doc.state().boxes.iter().flat_map(|b| b.tabs.iter()) {
        if tab.item_ids.contains(&item_id) {
            if matches!(tab.source, TabSource::FolderPortal { .. }) {
                in_portal = true;
            } else {
                in_non_portal = true;
            }
        }
    }
    in_portal && !in_non_portal
}
