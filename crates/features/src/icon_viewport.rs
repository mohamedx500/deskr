//! Live viewport icon coordinator (`256` GPU budget, lazy extraction, DPI fallback).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use deskr_core::{BoxId, IconSourceKey, ItemRef, RectDip, ViewMode, visible_item_range};
use deskr_platform::{IconProvider, IconRequest, IconRequestKind};
use deskr_ui_kit::{BitmapId, RendererBackend};

use crate::icon_cache::{IconCache, IconCacheConfig, IconCacheKey, quantize_icon_px};
use crate::icon_worker::IconWorkerPool;
use crate::store::IconCacheIndexEntry;

const UPLOAD_FRAME_BUDGET_US: u128 = 1_500;

/// Tuple describing an unboxed overlay icon query (`(source_key, path, content_stamp)`).
pub type UnboxedIconQuery = (IconSourceKey, PathBuf, Option<(u64, u64)>);

/// Coordinates lazy background icon extraction, DPI fallback bitmaps, and `256`-entry GPU residency.
pub struct IconViewportCoordinator {
    cache: IconCache,
    pool: IconWorkerPool,
    fallback_bitmaps: HashMap<IconSourceKey, BitmapId>,
    pending_gpu_uploads: bool,
}

impl IconViewportCoordinator {
    /// Creates a coordinator with `config` bounds and `threads` STA/background workers.
    #[must_use]
    pub fn new(
        provider: Arc<dyn IconProvider>,
        config: IconCacheConfig,
        threads: usize,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        Self {
            cache: IconCache::new(config),
            pool: IconWorkerPool::new(provider, threads.max(1), 256, wakeup),
            fallback_bitmaps: HashMap::new(),
            pending_gpu_uploads: false,
        }
    }

    /// Consumes and returns whether CPU-cached icons are awaiting another GPU upload frame.
    pub fn take_pending_gpu_uploads(&mut self) -> bool {
        std::mem::take(&mut self.pending_gpu_uploads)
    }

    /// Returns `true` when CPU-cached icons are still queued for GPU upload on a subsequent frame.
    #[must_use]
    pub const fn has_pending_gpu_uploads(&self) -> bool {
        self.pending_gpu_uploads
    }

    /// Reconfigures CPU/GPU cache budgets cleanly (`ConfigChangeMask::icon_budget`).
    pub fn reconfigure(&mut self, config: IconCacheConfig, renderer: &mut impl RendererBackend) {
        self.cache.reconfigure(config, renderer);
    }

    /// Drains up to `max_drain` completed worker icons into CPU storage and returns count drained.
    pub fn drain_completed(
        &mut self,
        max_drain: usize,
        renderer: &mut impl RendererBackend,
    ) -> usize {
        self.drain_completed_sources(max_drain, renderer).len()
    }

    /// Drains up to `max_drain` completed worker icons into CPU storage and returns their source keys.
    pub fn drain_completed_sources(
        &mut self,
        max_drain: usize,
        renderer: &mut impl RendererBackend,
    ) -> Vec<IconSourceKey> {
        let completed = self.pool.drain_completed(max_drain);
        let mut sources = Vec::with_capacity(completed.len());
        for item in completed {
            let src = item.key.source.clone();
            if let Ok(bitmap) = item.result {
                let _ = self
                    .cache
                    .insert_cpu_only(item.key, bitmap, item.content_stamp, renderer);
            }
            sources.push(src);
        }
        sources
    }

    fn lookup_valid_fallback(
        &mut self,
        source: &IconSourceKey,
        current_epoch: u64,
    ) -> Option<BitmapId> {
        let bmp = self.fallback_bitmaps.get(source).copied()?;
        if self.cache.contains_gpu_bitmap_id(bmp, current_epoch) {
            Some(bmp)
        } else {
            self.fallback_bitmaps.remove(source);
            None
        }
    }

    /// Resolves GPU [`BitmapId`]s ONLY for items intersecting `content_rect`, lazily queuing misses.
    pub fn resolve_visible_icons(
        &mut self,
        content_rect: RectDip,
        items: &[&ItemRef],
        view: &ViewMode,
        scroll_offset_dip: f32,
        dpi: f32,
        renderer: &mut impl RendererBackend,
    ) -> Vec<Option<BitmapId>> {
        let range = visible_item_range(content_rect, items.len(), view, scroll_offset_dip);
        let target_px = quantize_icon_px(f32::from(view.icon_size.dip()), dpi);
        let current_epoch = renderer.bitmap_epoch();
        let mut out = vec![None; items.len()];
        let mut pinned = HashSet::with_capacity(range.len().min(256));

        for idx in range.clone() {
            let item = items[idx];
            let key = IconCacheKey {
                source: item.source.clone(),
                target_px,
                kind: IconRequestKind::IconOrThumbnail,
            };
            let stamp = Some((item.metadata.size_bytes, item.metadata.modified_epoch_secs));
            let _ = self.cache.invalidate_if_stale(&key, stamp, renderer);
            if let Some(bmp) = self.cache.reuse_gpu_bitmap(&key, current_epoch) {
                pinned.insert(bmp);
                self.fallback_bitmaps.insert(item.source.clone(), bmp);
                out[idx] = Some(bmp);
            }
        }

        let mut uploads_halted = false;
        let t0 = Instant::now();
        for idx in range {
            if out[idx].is_some() {
                continue;
            }
            out[idx] = self.resolve_visible_miss(
                items[idx],
                target_px,
                current_epoch,
                t0,
                &mut uploads_halted,
                &mut pinned,
                renderer,
            );
        }

        let post_epoch = renderer.bitmap_epoch();
        for slot in &mut out {
            if let Some(bmp) = *slot
                && !self.cache.contains_gpu_bitmap_id(bmp, post_epoch)
            {
                *slot = None;
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_visible_miss(
        &mut self,
        item: &ItemRef,
        target_px: u32,
        current_epoch: u64,
        t0: Instant,
        uploads_halted: &mut bool,
        pinned: &mut HashSet<BitmapId>,
        renderer: &mut impl RendererBackend,
    ) -> Option<BitmapId> {
        let key = IconCacheKey {
            source: item.source.clone(),
            target_px,
            kind: IconRequestKind::IconOrThumbnail,
        };
        if let Some(byte_len) = self.cache.cpu_bitmap_byte_len(&key) {
            if !*uploads_halted {
                if t0.elapsed().as_micros() <= UPLOAD_FRAME_BUDGET_US {
                    if self.cache.would_evict_pinned_gpu(&key, byte_len, pinned) {
                        *uploads_halted = true;
                    } else if let Ok(Some(bmp)) = self.cache.get_bitmap(&key, renderer) {
                        pinned.insert(bmp);
                        self.fallback_bitmaps.insert(item.source.clone(), bmp);
                        return Some(bmp);
                    }
                } else {
                    self.pending_gpu_uploads = true;
                }
            }
        } else if !*uploads_halted {
            let stamp = Some((item.metadata.size_bytes, item.metadata.modified_epoch_secs));
            let req = IconRequest {
                path: PathBuf::from(&item.path),
                source_hint: Some(item.source.clone()),
                target_px,
                kind: IconRequestKind::IconOrThumbnail,
                crop_square: false,
            };
            let _ = self.pool.submit(key, req, stamp);
        }
        let fallback = self.lookup_valid_fallback(&item.source, current_epoch)?;
        self.cache.touch_gpu_bitmap_id(fallback, current_epoch);
        pinned.insert(fallback);
        Some(fallback)
    }

    /// Resolves GPU [`BitmapId`]s for unboxed desktop overlay items using the shared bounded GPU budget.
    pub fn resolve_unboxed_icons(
        &mut self,
        items: &[UnboxedIconQuery],
        icon_dip: f32,
        dpi: f32,
        renderer: &mut impl RendererBackend,
    ) -> Vec<Option<BitmapId>> {
        let target_px = quantize_icon_px(icon_dip, dpi);
        let current_epoch = renderer.bitmap_epoch();
        let mut out = vec![None; items.len()];
        let mut pinned = HashSet::with_capacity(items.len().min(256));
        for (idx, (source, _, stamp)) in items.iter().enumerate() {
            let key = IconCacheKey {
                source: source.clone(),
                target_px,
                kind: IconRequestKind::IconOrThumbnail,
            };
            let _ = self.cache.invalidate_if_stale(&key, *stamp, renderer);
            if let Some(bmp) = self.cache.reuse_gpu_bitmap(&key, current_epoch) {
                pinned.insert(bmp);
                self.fallback_bitmaps.insert(source.clone(), bmp);
                out[idx] = Some(bmp);
            }
        }
        let mut uploads_halted = false;
        let t0 = Instant::now();
        for (idx, (source, path, stamp)) in items.iter().enumerate() {
            if out[idx].is_some() {
                continue;
            }
            out[idx] = self.resolve_raw_miss(
                source,
                path,
                *stamp,
                target_px,
                current_epoch,
                t0,
                &mut uploads_halted,
                &mut pinned,
                renderer,
            );
        }
        let post_epoch = renderer.bitmap_epoch();
        for slot in &mut out {
            if let Some(bmp) = *slot
                && !self.cache.contains_gpu_bitmap_id(bmp, post_epoch)
            {
                *slot = None;
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_raw_miss(
        &mut self,
        source: &IconSourceKey,
        path: &std::path::Path,
        stamp: Option<(u64, u64)>,
        target_px: u32,
        current_epoch: u64,
        t0: Instant,
        uploads_halted: &mut bool,
        pinned: &mut HashSet<BitmapId>,
        renderer: &mut impl RendererBackend,
    ) -> Option<BitmapId> {
        let key = IconCacheKey {
            source: source.clone(),
            target_px,
            kind: IconRequestKind::IconOrThumbnail,
        };
        if let Some(byte_len) = self.cache.cpu_bitmap_byte_len(&key) {
            if !*uploads_halted {
                if t0.elapsed().as_micros() <= UPLOAD_FRAME_BUDGET_US {
                    if self.cache.would_evict_pinned_gpu(&key, byte_len, pinned) {
                        *uploads_halted = true;
                    } else if let Ok(Some(bmp)) = self.cache.get_bitmap(&key, renderer) {
                        pinned.insert(bmp);
                        self.fallback_bitmaps.insert(source.clone(), bmp);
                        return Some(bmp);
                    }
                } else {
                    self.pending_gpu_uploads = true;
                }
            }
        } else if !*uploads_halted {
            let req = IconRequest {
                path: path.to_path_buf(),
                source_hint: Some(source.clone()),
                target_px,
                kind: IconRequestKind::IconOrThumbnail,
                crop_square: false,
            };
            let _ = self.pool.submit(key, req, stamp);
        }
        let fallback = self.lookup_valid_fallback(source, current_epoch)?;
        self.cache.touch_gpu_bitmap_id(fallback, current_epoch);
        pinned.insert(fallback);
        Some(fallback)
    }

    /// Invalidates stale [`IconCache`] and fallback entries reported by a reconcile pass.
    pub fn invalidate_stale(
        &mut self,
        report: &crate::portal_inbox::ReconcileReport,
        renderer: &mut impl RendererBackend,
    ) -> usize {
        for (source, _) in &report.invalidated_icons {
            self.fallback_bitmaps.remove(source);
        }
        crate::portal_inbox::invalidate_stale_icons(report, &mut self.cache, renderer)
    }

    /// Invalidates icons for `sources` (e.g., `"Refresh icons"` on one box).
    pub fn refresh_sources(
        &mut self,
        sources: &[IconSourceKey],
        renderer: &mut impl RendererBackend,
    ) {
        for src in sources {
            self.fallback_bitmaps.remove(src);
            self.cache.invalidate_source(src, renderer);
        }
    }

    /// Invalidates every cached icon and clears fallback bitmaps.
    pub fn refresh_all(&mut self, renderer: &mut impl RendererBackend) {
        self.fallback_bitmaps.clear();
        self.cache.invalidate_all(renderer);
    }

    /// Exports bounded index entries for debounced `redb` persistence flushes.
    #[must_use]
    pub fn export_index_entries(&self, now_epoch_secs: u64) -> Vec<IconCacheIndexEntry> {
        self.cache.export_index_entries(now_epoch_secs)
    }

    /// Returns `(cpu_entries, gpu_entries, in_flight)` metrics for tests and diagnostics.
    #[must_use]
    pub fn stats(&self) -> (usize, usize, usize) {
        (
            self.cache.len(),
            self.cache.gpu_len(),
            self.pool.in_flight_count(),
        )
    }

    /// Returns `true` if `id` is currently GPU-resident at `current_epoch`.
    #[must_use]
    pub fn contains_gpu_bitmap_id(&self, id: BitmapId, current_epoch: u64) -> bool {
        self.cache.contains_gpu_bitmap_id(id, current_epoch)
    }

    /// Returns read-only access to the underlying [`IconCache`].
    #[must_use]
    pub const fn cache(&self) -> &IconCache {
        &self.cache
    }

    /// Placeholder box helper to invalidate all items belonging to a specific box.
    pub fn refresh_box(
        &mut self,
        _box_id: BoxId,
        sources: &[IconSourceKey],
        renderer: &mut impl RendererBackend,
    ) {
        self.refresh_sources(sources, renderer);
    }
}

#[cfg(test)]
#[path = "icon_viewport_tests.rs"]
mod tests;
