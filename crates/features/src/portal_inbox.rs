//! Live directory-watch, desktop-inbox routing, and portal-tab reconciliation coordinator.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use deskr_core::config::BoxesConfig;
use deskr_core::{
    BoxPlacement, DesktopDocument, IconSourceKey, TabId, TabSource, normalize_path_key,
};
use deskr_platform::{
    DesktopFolders, DirectoryScanner, DirectoryWatchHandle, FileWatcher, IconRequestKind,
    WatchConfig,
};
use deskr_ui_kit::RendererBackend;

use crate::FeatureError;
use crate::icon_cache::{ICON_PX_BUCKETS, IconCache, IconCacheKey};
use crate::persistence::DebouncedPersistence;
use crate::watcher_coalescer::{CoalescedWatchBatch, CoalescerConfig, WatchId, WatcherCoalescer};

/// Summary of state changes and stale icon keys produced by reconciliation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReconcileReport {
    /// `true` if `DesktopDocument` changed and persistence should be marked dirty.
    pub changed: bool,
    /// `true` if a watched desktop directory changed (triggers `UnboxedDesktopOverlay` rescan).
    pub desktop_changed: bool,
    /// Tabs whose item membership or item metadata changed.
    pub changed_tabs: Vec<TabId>,
    /// `(source, new_content_stamp)` pairs to invalidate via [`IconCache::invalidate_if_stale`].
    pub invalidated_icons: Vec<(IconSourceKey, Option<(u64, u64)>)>,
}

impl ReconcileReport {
    pub(crate) fn push_tab(&mut self, tab_id: TabId) {
        if !self.changed_tabs.contains(&tab_id) {
            self.changed_tabs.push(tab_id);
        }
    }

    pub(crate) fn record_icon(&mut self, source: IconSourceKey, stamp: Option<(u64, u64)>) {
        self.invalidated_icons.push((source, stamp));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum WatchTargetKind {
    UserDesktop,
    PublicDesktop,
    FolderPortal {
        normalized_root: String,
        recursive: bool,
    },
}

pub(crate) struct ActiveWatch {
    pub(crate) kind: WatchTargetKind,
    pub(crate) root: PathBuf,
    pub(crate) handle: Box<dyn DirectoryWatchHandle>,
}

/// Invalidates stale [`IconCache`] entries reported in [`ReconcileReport`].
pub fn invalidate_stale_icons(
    report: &ReconcileReport,
    cache: &mut IconCache,
    renderer: &mut impl RendererBackend,
) -> usize {
    let kinds = [
        IconRequestKind::IconOrThumbnail,
        IconRequestKind::IconOnly,
        IconRequestKind::ThumbnailOnly,
    ];
    let mut removed = 0usize;
    for (source, stamp) in &report.invalidated_icons {
        for &target_px in ICON_PX_BUCKETS {
            for kind in kinds {
                let key = IconCacheKey {
                    source: source.clone(),
                    target_px,
                    kind,
                };
                if cache.invalidate_if_stale(&key, *stamp, renderer) {
                    removed += 1;
                }
            }
        }
    }
    removed
}

/// Coordinates [`FileWatcher`], [`DirectoryScanner`], [`WatcherCoalescer`], and [`DesktopDocument`].
pub struct PortalInboxCoordinator {
    pub(crate) watcher: Arc<dyn FileWatcher>,
    pub(crate) scanner: Arc<dyn DirectoryScanner>,
    pub(crate) desktop_folders: DesktopFolders,
    pub(crate) coalescer: WatcherCoalescer,
    pub(crate) batch_rx: mpsc::Receiver<CoalescedWatchBatch>,
    pub(crate) default_inbox_placement: BoxPlacement,
    pub(crate) next_watch_id: u64,
    pub(crate) watches: BTreeMap<WatchId, ActiveWatch>,
}

impl PortalInboxCoordinator {
    /// Creates a coordinator using OS known-folder paths from `scanner.desktop_folders()`.
    pub fn new(
        watcher: Arc<dyn FileWatcher>,
        scanner: Arc<dyn DirectoryScanner>,
        coalescer_cfg: CoalescerConfig,
        default_inbox_placement: BoxPlacement,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, FeatureError> {
        let desktop_folders = scanner.desktop_folders()?;
        Self::with_desktop_folders(
            watcher,
            scanner,
            desktop_folders,
            coalescer_cfg,
            default_inbox_placement,
            wakeup,
        )
    }

    /// Creates a coordinator with explicit `desktop_folders` (for isolated tests).
    pub fn with_desktop_folders(
        watcher: Arc<dyn FileWatcher>,
        scanner: Arc<dyn DirectoryScanner>,
        desktop_folders: DesktopFolders,
        coalescer_cfg: CoalescerConfig,
        default_inbox_placement: BoxPlacement,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, FeatureError> {
        let (batch_tx, batch_rx) = mpsc::channel();
        let coalescer = WatcherCoalescer::spawn(coalescer_cfg, batch_tx, wakeup)?;
        Ok(Self {
            watcher,
            scanner,
            desktop_folders,
            coalescer,
            batch_rx,
            default_inbox_placement,
            next_watch_id: 1,
            watches: BTreeMap::new(),
        })
    }

    /// Synchronizes active OS directory watches with `doc`'s `FolderPortal`s and `config`.
    pub fn sync_watches(
        &mut self,
        doc: &DesktopDocument,
        config: &BoxesConfig,
    ) -> Result<(), FeatureError> {
        self.sync_watches_with_desktop(doc, config, false)
    }

    /// Synchronizes watches, optionally watching User + Public Desktop for `UnboxedDesktopOverlay`.
    pub fn sync_watches_with_desktop(
        &mut self,
        doc: &DesktopDocument,
        config: &BoxesConfig,
        watch_desktop_for_overlay: bool,
    ) -> Result<(), FeatureError> {
        let desired = self.desired_watch_targets(doc, config, watch_desktop_for_overlay);
        let stale_ids: Vec<WatchId> = self
            .watches
            .iter()
            .filter(|(_, w)| !desired.contains_key(&w.kind))
            .map(|(&id, _)| id)
            .collect();
        for id in stale_ids {
            if let Some(w) = self.watches.remove(&id) {
                w.handle.stop()?;
            }
        }

        for (kind, (root, recursive)) in desired {
            if self.watches.values().any(|w| w.kind == kind) {
                continue;
            }
            let watch_id = WatchId(self.next_watch_id);
            self.next_watch_id = self.next_watch_id.saturating_add(1);
            let sink = self.coalescer.sink_for(watch_id, root.clone());
            let handle = self.watcher.watch(
                WatchConfig {
                    root: root.clone(),
                    recursive,
                },
                sink,
            )?;
            self.watches
                .insert(watch_id, ActiveWatch { kind, root, handle });
        }
        Ok(())
    }

    /// Drains all currently queued [`CoalescedWatchBatch`]es without blocking.
    #[must_use]
    pub fn poll_batches(&self) -> Vec<CoalescedWatchBatch> {
        self.batch_rx.try_iter().collect()
    }

    /// Returns the number of currently active directory watches.
    #[must_use]
    pub fn active_watch_count(&self) -> usize {
        self.watches.len()
    }

    /// Returns how many times the underlying coalescer thread woke from idle sleep.
    #[must_use]
    pub fn coalescer_wakeup_count(&self) -> u64 {
        self.coalescer.wakeup_count()
    }

    /// Stops all active watches and shuts down the coalescer thread.
    pub fn stop(&mut self) {
        let watches = std::mem::take(&mut self.watches);
        for (_, w) in watches {
            let _ = w.handle.stop();
        }
        self.coalescer.stop();
    }

    /// Performs an initial scan of all active `FolderPortal`s and (when opted in) desktop roots.
    pub fn reconcile_initial(
        &self,
        doc: &mut DesktopDocument,
        config: &BoxesConfig,
        persistence: Option<&mut DebouncedPersistence>,
        now: Duration,
        now_epoch_secs: u64,
    ) -> Result<ReconcileReport, FeatureError> {
        let mut report = ReconcileReport::default();
        self.reconcile_all_portals(doc, now_epoch_secs, &mut report)?;
        if config.auto_route_desktop_to_inbox {
            self.reconcile_all_desktops(doc, config, now, now_epoch_secs, &mut report)?;
        }
        if report.changed
            && let Some(p) = persistence
        {
            p.mark_dirty(now);
        }
        Ok(report)
    }

    /// Applies coalesced watch batches to `doc`, marking `persistence` dirty only on actual changes.
    pub fn apply_batches(
        &self,
        batches: &[CoalescedWatchBatch],
        doc: &mut DesktopDocument,
        config: &BoxesConfig,
        persistence: Option<&mut DebouncedPersistence>,
        now: Duration,
        now_epoch_secs: u64,
    ) -> Result<ReconcileReport, FeatureError> {
        let mut report = ReconcileReport::default();
        for batch in batches {
            self.apply_single_batch(batch, doc, config, now_epoch_secs, &mut report)?;
        }
        if report.changed
            && let Some(p) = persistence
        {
            p.mark_dirty(now);
        }
        Ok(report)
    }

    fn desired_watch_targets(
        &self,
        doc: &DesktopDocument,
        config: &BoxesConfig,
        watch_desktop_for_overlay: bool,
    ) -> BTreeMap<WatchTargetKind, (PathBuf, bool)> {
        let mut out = BTreeMap::new();
        if config.auto_route_desktop_to_inbox || watch_desktop_for_overlay {
            out.insert(
                WatchTargetKind::UserDesktop,
                (self.desktop_folders.user_desktop.clone(), false),
            );
            if (config.route_public_desktop || watch_desktop_for_overlay)
                && let Some(pub_dir) = &self.desktop_folders.public_desktop
            {
                out.insert(WatchTargetKind::PublicDesktop, (pub_dir.clone(), false));
            }
        }
        for tab in doc.state().boxes.iter().flat_map(|b| b.tabs.iter()) {
            if let TabSource::FolderPortal {
                root_path,
                recursive,
                ..
            } = &tab.source
            {
                let norm = normalize_path_key(root_path);
                if !norm.is_empty() {
                    out.insert(
                        WatchTargetKind::FolderPortal {
                            normalized_root: norm,
                            recursive: *recursive,
                        },
                        (PathBuf::from(root_path), *recursive),
                    );
                }
            }
        }
        out
    }
}

impl Drop for PortalInboxCoordinator {
    fn drop(&mut self) {
        self.stop();
    }
}
