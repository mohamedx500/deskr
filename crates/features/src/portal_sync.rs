//! Portal-tab watch-batch reconciliation helpers for [`PortalInboxCoordinator`].

use std::collections::BTreeMap;
use std::path::Path;

use deskr_core::{
    DesktopDocument, IconSourceKey, ItemId, ItemObservation, ItemRef, TabId, TabSource,
    matches_folder_portal, normalize_path_key,
};
use deskr_platform::{ScanOptions, WatchEvent};

use crate::FeatureError;
use crate::portal_inbox::{PortalInboxCoordinator, ReconcileReport};

impl PortalInboxCoordinator {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_portal_batch(
        &self,
        normalized_root: &str,
        recursive: bool,
        root: &Path,
        batch: &crate::watcher_coalescer::CoalescedWatchBatch,
        doc: &mut DesktopDocument,
        now_epoch_secs: u64,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        let matching_tabs = matching_portal_tabs(doc, normalized_root, recursive);
        if matching_tabs.is_empty() {
            return Ok(());
        }
        if batch.needs_full_rescan {
            let entries = self.scanner.scan_directory(
                root,
                ScanOptions {
                    recursive,
                    include_hidden: false,
                    include_system: false,
                },
            )?;
            let obs: Vec<ItemObservation> = entries.iter().map(|e| e.to_observation()).collect();
            for (tab_id, ..) in matching_tabs {
                let sync = doc.apply_portal_snapshot(tab_id, obs.clone(), now_epoch_secs)?;
                if sync.changed {
                    report.changed = true;
                    report.push_tab(tab_id);
                }
            }
            return Ok(());
        }
        for (tab_id, tab_root, inc, exc) in matching_tabs {
            let ctx = PortalEventCtx {
                tab_id,
                tab_root: &tab_root,
                recursive,
                inc: &inc,
                exc: &exc,
                now_epoch_secs,
            };
            self.apply_portal_events_to_tab(&ctx, &batch.events, doc, report)?;
        }
        Ok(())
    }

    fn apply_portal_events_to_tab(
        &self,
        ctx: &PortalEventCtx<'_>,
        events: &[WatchEvent],
        doc: &mut DesktopDocument,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        let mut touched_paths: BTreeMap<String, ItemId> = BTreeMap::new();
        let mut deferred_removals: Vec<&Path> = Vec::new();
        let mut deferred_rename_olds: Vec<(&Path, Option<ItemId>)> = Vec::new();
        for ev in events {
            match ev {
                WatchEvent::Created(p) | WatchEvent::Modified(p) => {
                    let norm = normalize_path_key(&p.to_string_lossy());
                    if let Some(id) = self.upsert_portal_path(ctx, p, doc, report)? {
                        touched_paths.insert(norm, id);
                    } else {
                        touched_paths.remove(&norm);
                        deferred_removals.push(p.as_path());
                    }
                }
                WatchEvent::Renamed { old_path, new_path } => {
                    let new_norm = normalize_path_key(&new_path.to_string_lossy());
                    let upserted = self.upsert_portal_path(ctx, new_path, doc, report)?;
                    if let Some(id) = upserted {
                        touched_paths.insert(new_norm, id);
                    } else {
                        touched_paths.remove(&new_norm);
                        deferred_removals.push(new_path.as_path());
                    }
                    deferred_rename_olds.push((old_path.as_path(), upserted));
                }
                WatchEvent::Removed(p) => deferred_removals.push(p.as_path()),
                WatchEvent::OverflowRescanRequired => {}
            }
        }
        self.finish_portal_batch_removals(
            ctx,
            deferred_rename_olds,
            deferred_removals,
            touched_paths,
            doc,
            report,
        )
    }

    fn finish_portal_batch_removals(
        &self,
        ctx: &PortalEventCtx<'_>,
        deferred_rename_olds: Vec<(&Path, Option<ItemId>)>,
        deferred_removals: Vec<&Path>,
        touched_paths: BTreeMap<String, ItemId>,
        doc: &mut DesktopDocument,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        for (old_path, upserted) in deferred_rename_olds {
            if !self.is_active_portal_entry(ctx, old_path)? {
                self.remove_portal_path_excluding(ctx.tab_id, old_path, upserted, doc, report)?;
            }
        }
        for p in deferred_removals {
            let norm = normalize_path_key(&p.to_string_lossy());
            if !touched_paths.contains_key(&norm) && !self.is_active_portal_entry(ctx, p)? {
                self.remove_portal_norm_path_excluding(ctx.tab_id, &norm, None, doc, report)?;
            }
        }
        for (norm_path, winner_id) in touched_paths {
            self.remove_portal_norm_path_excluding(
                ctx.tab_id,
                &norm_path,
                Some(winner_id),
                doc,
                report,
            )?;
        }
        Ok(())
    }

    fn is_active_portal_entry(
        &self,
        ctx: &PortalEventCtx<'_>,
        path: &Path,
    ) -> Result<bool, FeatureError> {
        let opts = ScanOptions {
            recursive: ctx.recursive,
            include_hidden: false,
            include_system: false,
        };
        let Some(entry) = self.scanner.inspect_entry(path, opts)? else {
            return Ok(false);
        };
        Ok(matches_folder_portal(
            ctx.tab_root,
            ctx.recursive,
            ctx.inc,
            ctx.exc,
            &entry.path.to_string_lossy(),
        ))
    }

    fn upsert_portal_path(
        &self,
        ctx: &PortalEventCtx<'_>,
        path: &Path,
        doc: &mut DesktopDocument,
        report: &mut ReconcileReport,
    ) -> Result<Option<ItemId>, FeatureError> {
        let opts = ScanOptions {
            recursive: ctx.recursive,
            include_hidden: false,
            include_system: false,
        };
        if let Some(entry) = self.scanner.inspect_entry(path, opts)?
            && matches_folder_portal(
                ctx.tab_root,
                ctx.recursive,
                ctx.inc,
                ctx.exc,
                &entry.path.to_string_lossy(),
            )
        {
            let obs = entry.to_observation();
            let before_tab = tab_item_ids(doc, ctx.tab_id);
            let before_item = find_item_snapshot(doc, &obs);
            let item_id = doc.add_item(ctx.tab_id, obs, ctx.now_epoch_secs)?;
            doc.sort_tab_if_needed(ctx.tab_id);
            let after_tab = tab_item_ids(doc, ctx.tab_id);
            let item_changed = doc.state().items.get(&item_id) != before_item.as_ref();
            if item_changed || before_tab != after_tab {
                let stamp = (
                    entry.metadata.size_bytes,
                    entry.metadata.modified_epoch_secs,
                );
                report.record_icon(entry.source, Some(stamp));
                report.changed = true;
                report.push_tab(ctx.tab_id);
            }
            Ok(Some(item_id))
        } else {
            Ok(None)
        }
    }

    fn remove_portal_path_excluding(
        &self,
        tab_id: TabId,
        path: &Path,
        exclude_item: Option<ItemId>,
        doc: &mut DesktopDocument,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        let norm = normalize_path_key(&path.to_string_lossy());
        self.remove_portal_norm_path_excluding(tab_id, &norm, exclude_item, doc, report)
    }

    fn remove_portal_norm_path_excluding(
        &self,
        tab_id: TabId,
        norm_path: &str,
        exclude_item: Option<ItemId>,
        doc: &mut DesktopDocument,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        let matches: Vec<(ItemId, IconSourceKey)> = doc
            .state()
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .find(|t| t.id == tab_id)
            .map(|t| {
                t.item_ids
                    .iter()
                    .filter_map(|&id| {
                        if Some(id) == exclude_item {
                            return None;
                        }
                        doc.state()
                            .items
                            .get(&id)
                            .filter(|it| normalize_path_key(&it.path) == norm_path)
                            .map(|it| (id, it.source.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (id, src) in matches {
            if doc.remove_tab_item_and_prune(tab_id, id)? {
                report.record_icon(src, None);
                report.changed = true;
                report.push_tab(tab_id);
            }
        }
        Ok(())
    }
}

fn tab_item_ids(doc: &DesktopDocument, tab_id: TabId) -> Vec<ItemId> {
    doc.state()
        .boxes
        .iter()
        .flat_map(|b| b.tabs.iter())
        .find(|t| t.id == tab_id)
        .map(|t| t.item_ids.clone())
        .unwrap_or_default()
}

fn find_item_snapshot(doc: &DesktopDocument, obs: &ItemObservation) -> Option<ItemRef> {
    if let IconSourceKey::FileId { .. } = &obs.source
        && let Some(item) = doc
            .state()
            .items
            .values()
            .find(|it| it.source == obs.source)
    {
        return Some(item.clone());
    }
    let norm = normalize_path_key(&obs.path);
    doc.state()
        .items
        .values()
        .find(|it| {
            (matches!(obs.source, IconSourceKey::Path(_))
                || matches!(it.source, IconSourceKey::Path(_)))
                && normalize_path_key(&it.path) == norm
        })
        .cloned()
}

struct PortalEventCtx<'a> {
    tab_id: TabId,
    tab_root: &'a str,
    recursive: bool,
    inc: &'a [String],
    exc: &'a [String],
    now_epoch_secs: u64,
}

fn matching_portal_tabs(
    doc: &DesktopDocument,
    normalized_root: &str,
    recursive: bool,
) -> Vec<(TabId, String, Vec<String>, Vec<String>)> {
    doc.state()
        .boxes
        .iter()
        .flat_map(|b| b.tabs.iter())
        .filter_map(|t| match &t.source {
            TabSource::FolderPortal {
                root_path,
                recursive: tab_rec,
                include_globs,
                exclude_globs,
            } if *tab_rec == recursive && normalize_path_key(root_path) == normalized_root => {
                Some((
                    t.id,
                    root_path.clone(),
                    include_globs.clone(),
                    exclude_globs.clone(),
                ))
            }
            _ => None,
        })
        .collect()
}
