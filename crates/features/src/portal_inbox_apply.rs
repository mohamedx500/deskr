//! Reconciliation helpers for [`PortalInboxCoordinator`].

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use deskr_core::config::BoxesConfig;
use deskr_core::{
    DesktopDocument, IconSourceKey, ItemAvailability, ItemId, ItemObservation, RuleEvalContext,
    TabId, TabSource, normalize_path_key,
};
use deskr_platform::{ScanOptions, WatchEvent};

use crate::FeatureError;
use crate::persistence::DebouncedPersistence;
use crate::portal_inbox::{PortalInboxCoordinator, ReconcileReport, WatchTargetKind};
use crate::tab_sources::{DesktopOrigin, TabSourceCoordinator};
use crate::watcher_coalescer::CoalescedWatchBatch;

impl PortalInboxCoordinator {
    pub(crate) fn apply_single_batch(
        &self,
        batch: &CoalescedWatchBatch,
        doc: &mut DesktopDocument,
        config: &BoxesConfig,
        now_epoch_secs: u64,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        let Some(watch) = self.watches.get(&batch.watch_id) else {
            return Ok(());
        };
        match &watch.kind {
            WatchTargetKind::UserDesktop => {
                report.desktop_changed = true;
                if config.auto_route_desktop_to_inbox {
                    self.apply_desktop_batch(
                        DesktopOrigin::UserDesktop, &watch.root, batch, doc, config,
                        now_epoch_secs, report,
                    )
                } else {
                    self.reconcile_overlay_desktop_batch(batch, doc, now_epoch_secs, report)
                }
            }
            WatchTargetKind::PublicDesktop => {
                report.desktop_changed = true;
                if config.auto_route_desktop_to_inbox && config.route_public_desktop {
                    self.apply_desktop_batch(
                        DesktopOrigin::PublicDesktop, &watch.root, batch, doc, config,
                        now_epoch_secs, report,
                    )
                } else {
                    self.reconcile_overlay_desktop_batch(batch, doc, now_epoch_secs, report)
                }
            }
            WatchTargetKind::FolderPortal {
                normalized_root,
                recursive,
            } => self.apply_portal_batch(
                normalized_root,
                *recursive,
                &watch.root,
                batch,
                doc,
                now_epoch_secs,
                report,
            ),
        }
    }

    fn reconcile_overlay_desktop_batch(
        &self,
        batch: &CoalescedWatchBatch,
        doc: &mut DesktopDocument,
        now_epoch_secs: u64,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        for ev in &batch.events {
            match ev {
                WatchEvent::Created(p) | WatchEvent::Modified(p) => {
                    self.reconcile_existing_boxed_path(p, doc, report)?;
                }
                WatchEvent::Renamed { old_path, new_path } => {
                    let kept = self.reconcile_existing_boxed_path(new_path, doc, report)?;
                    if self.scanner.inspect_entry(old_path, ScanOptions::default())?.is_none() {
                        let norm = normalize_path_key(&old_path.to_string_lossy());
                        self.mark_desktop_norm_path_missing_excluding(&norm, kept, doc, now_epoch_secs, report)?;
                    }
                }
                WatchEvent::Removed(p) => {
                    if self.scanner.inspect_entry(p, ScanOptions::default())?.is_none() {
                        let norm = normalize_path_key(&p.to_string_lossy());
                        self.mark_desktop_norm_path_missing_excluding(&norm, None, doc, now_epoch_secs, report)?;
                    }
                }
                WatchEvent::OverflowRescanRequired => {}
            }
        }
        Ok(())
    }

    fn reconcile_existing_boxed_path(
        &self,
        path: &Path,
        doc: &mut DesktopDocument,
        report: &mut ReconcileReport,
    ) -> Result<Option<ItemId>, FeatureError> {
        if let Some(entry) = self.scanner.inspect_entry(path, ScanOptions::default())? {
            let stamp = (entry.metadata.size_bytes, entry.metadata.modified_epoch_secs);
            let source = entry.source.clone();
            if let Some(id) = doc.reconcile_item(entry.to_observation()) {
                report.record_icon(source, Some(stamp));
                report.changed = true;
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    pub(crate) fn reconcile_all_portals(
        &self,
        doc: &mut DesktopDocument,
        now_epoch_secs: u64,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        let portals: Vec<(TabId, String, bool)> = doc
            .state()
            .boxes
            .iter()
            .flat_map(|b| b.tabs.iter())
            .filter_map(|t| match &t.source {
                TabSource::FolderPortal {
                    root_path,
                    recursive,
                    ..
                } => Some((t.id, root_path.clone(), *recursive)),
                _ => None,
            })
            .collect();

        for (tab_id, root, recursive) in portals {
            let entries = self.scanner.scan_directory(
                Path::new(&root),
                ScanOptions {
                    recursive,
                    include_hidden: false,
                    include_system: false,
                },
            )?;
            let obs: Vec<ItemObservation> = entries.iter().map(|e| e.to_observation()).collect();
            let sync = doc.apply_portal_snapshot(tab_id, obs, now_epoch_secs)?;
            if sync.changed {
                report.changed = true;
                report.push_tab(tab_id);
            }
        }
        Ok(())
    }

    pub(crate) fn reconcile_all_desktops(
        &self,
        doc: &mut DesktopDocument,
        config: &BoxesConfig,
        now: Duration,
        now_epoch_secs: u64,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        let user_entries = self
            .scanner
            .scan_directory(&self.desktop_folders.user_desktop, ScanOptions::default())?;
        let user_obs: Vec<ItemObservation> =
            user_entries.iter().map(|e| e.to_observation()).collect();
        let mut roots = vec![
            self.desktop_folders
                .user_desktop
                .to_string_lossy()
                .into_owned(),
        ];

        let public_obs = if config.route_public_desktop
            && let Some(pub_dir) = &self.desktop_folders.public_desktop
        {
            roots.push(pub_dir.to_string_lossy().into_owned());
            self.scanner
                .scan_directory(pub_dir, ScanOptions::default())?
                .into_iter()
                .map(|e| e.to_observation())
                .collect()
        } else {
            Vec::new()
        };

        let mut tab_coord = TabSourceCoordinator::new();
        let mut dummy_persist = DebouncedPersistence::default();
        let missing = tab_coord.reconcile_desktop_snapshot(
            user_obs,
            public_obs,
            &roots,
            doc,
            &mut dummy_persist,
            config,
            self.default_inbox_placement.clone(),
            now,
            now_epoch_secs,
        )?;
        if dummy_persist.is_dirty() || missing > 0 {
            report.changed = true;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_desktop_batch(
        &self,
        _origin: DesktopOrigin,
        root: &Path,
        batch: &CoalescedWatchBatch,
        doc: &mut DesktopDocument,
        config: &BoxesConfig,
        now_epoch_secs: u64,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        if batch.needs_full_rescan {
            return self.rescan_desktop_root(root, doc, config, now_epoch_secs, report);
        }
        let ctx = RuleEvalContext { now_epoch_secs };
        let mut touched_paths: BTreeMap<String, ItemId> = BTreeMap::new();
        let mut deferred_removals: Vec<&Path> = Vec::new();
        let mut deferred_rename_olds: Vec<(&Path, Option<ItemId>)> = Vec::new();
        for ev in &batch.events {
            match ev {
                WatchEvent::Created(p) | WatchEvent::Modified(p) => {
                    let norm = normalize_path_key(&p.to_string_lossy());
                    if let Some(id) = self.route_desktop_path(p, doc, config, ctx, report)? {
                        touched_paths.insert(norm, id);
                    } else {
                        touched_paths.remove(&norm);
                    }
                }
                WatchEvent::Renamed { old_path, new_path } => {
                    let new_norm = normalize_path_key(&new_path.to_string_lossy());
                    let routed = self.route_desktop_path(new_path, doc, config, ctx, report)?;
                    if let Some(id) = routed {
                        touched_paths.insert(new_norm, id);
                    } else {
                        touched_paths.remove(&new_norm);
                    }
                    deferred_rename_olds.push((old_path.as_path(), routed));
                }
                WatchEvent::Removed(p) => deferred_removals.push(p.as_path()),
                WatchEvent::OverflowRescanRequired => {}
            }
        }
        self.finish_desktop_batch_removals(
            deferred_rename_olds,
            deferred_removals,
            touched_paths,
            doc,
            now_epoch_secs,
            report,
        )
    }

    fn finish_desktop_batch_removals(
        &self,
        deferred_rename_olds: Vec<(&Path, Option<ItemId>)>,
        deferred_removals: Vec<&Path>,
        touched_paths: BTreeMap<String, ItemId>,
        doc: &mut DesktopDocument,
        now_epoch_secs: u64,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        for (old_path, routed) in deferred_rename_olds {
            if self.scanner.inspect_entry(old_path, ScanOptions::default())?.is_none() {
                let old_norm = normalize_path_key(&old_path.to_string_lossy());
                self.mark_desktop_norm_path_missing_excluding(&old_norm, routed, doc, now_epoch_secs, report)?;
            }
        }
        for p in deferred_removals {
            let norm = normalize_path_key(&p.to_string_lossy());
            if !touched_paths.contains_key(&norm)
                && self.scanner.inspect_entry(p, ScanOptions::default())?.is_none()
            {
                self.mark_desktop_norm_path_missing_excluding(&norm, None, doc, now_epoch_secs, report)?;
            }
        }
        for (norm_path, winner_id) in touched_paths {
            self.mark_desktop_norm_path_missing_excluding(&norm_path, Some(winner_id), doc, now_epoch_secs, report)?;
        }
        Ok(())
    }

    fn rescan_desktop_root(
        &self,
        root: &Path,
        doc: &mut DesktopDocument,
        config: &BoxesConfig,
        now_epoch_secs: u64,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        let entries = self.scanner.scan_directory(root, ScanOptions::default())?;
        let obs: Vec<ItemObservation> = entries.iter().map(|e| e.to_observation()).collect();
        let root_str = root.to_string_lossy().into_owned();
        let mut tab_coord = TabSourceCoordinator::new();
        let mut dummy = DebouncedPersistence::default();
        tab_coord.reconcile_desktop_snapshot(
            obs,
            Vec::new(),
            &[root_str],
            doc,
            &mut dummy,
            config,
            self.default_inbox_placement.clone(),
            Duration::ZERO,
            now_epoch_secs,
        )?;
        if dummy.is_dirty() {
            report.changed = true;
        }
        Ok(())
    }

    fn route_desktop_path(
        &self,
        path: &Path,
        doc: &mut DesktopDocument,
        config: &BoxesConfig,
        ctx: RuleEvalContext,
        report: &mut ReconcileReport,
    ) -> Result<Option<ItemId>, FeatureError> {
        if let Some(entry) = self.scanner.inspect_entry(path, ScanOptions::default())? {
            let stamp = (
                entry.metadata.size_bytes,
                entry.metadata.modified_epoch_secs,
            );
            let source = entry.source.clone();
            let outcome = doc.route_desktop_observation(
                entry.to_observation(),
                &config.inbox_box_name,
                self.default_inbox_placement.clone(),
                ctx,
            )?;
            if outcome.changed {
                report.record_icon(source, Some(stamp));
                report.changed = true;
            }
            return Ok(Some(outcome.item_id));
        }
        Ok(None)
    }

    fn mark_desktop_norm_path_missing_excluding(
        &self,
        norm: &str,
        exclude_item: Option<ItemId>,
        doc: &mut DesktopDocument,
        now_epoch_secs: u64,
        report: &mut ReconcileReport,
    ) -> Result<(), FeatureError> {
        let stale: Vec<(ItemId, IconSourceKey)> =
            find_available_items_by_path(doc, norm, exclude_item);
        for (id, src) in stale {
            doc.mark_item_missing(id, now_epoch_secs)?;
            report.record_icon(src, None);
            report.changed = true;
        }
        Ok(())
    }
}

fn find_available_items_by_path(
    doc: &DesktopDocument,
    norm_path: &str,
    exclude_item: Option<ItemId>,
) -> Vec<(ItemId, IconSourceKey)> {
    doc.state()
        .items
        .iter()
        .filter(|&(id, it)| {
            Some(*id) != exclude_item
                && matches!(it.availability, ItemAvailability::Available)
                && normalize_path_key(&it.path) == norm_path
        })
        .map(|(&id, it)| (id, it.source.clone()))
        .collect()
}
