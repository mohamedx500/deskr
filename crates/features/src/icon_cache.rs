//! Bounded O(1) two-tier LRU icon cache (CPU pixel buffer + decoupled GPU bitmap budget).

use std::collections::HashMap;

use deskr_core::IconSourceKey;
use deskr_platform::{DecodedBitmap, IconRequestKind};
use deskr_ui_kit::{BitmapId, RendererBackend, UiError};

pub use crate::icon_worker::{CompletedIcon, IconWorkerPool};

/// Default CPU pixel cache ceiling (`8 MiB`, keeping boxes-only RSS well below `30 MB`).
pub const DEFAULT_ICON_CACHE_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Default maximum resident CPU icon/thumbnail entries in [`IconCache`].
pub const DEFAULT_ICON_CACHE_MAX_ENTRIES: usize = 512;

/// Default active GPU `ID2D1Bitmap1` residency ceiling (`4 MiB`, ADR-0007).
pub const DEFAULT_GPU_BITMAP_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Default maximum active GPU `ID2D1Bitmap1` bitmaps (`256`, ADR-0007).
pub const DEFAULT_GPU_BITMAP_MAX_ENTRIES: usize = 256;

/// Canonical physical pixel buckets for DPI-scaled icons (`96`..`200%+` DPI).
pub const ICON_PX_BUCKETS: &[u32] = &[16, 20, 24, 32, 40, 48, 64, 72, 96, 128, 256];

/// Quantizes `logical_dip * (dpi / 96.0)` up to the nearest [`ICON_PX_BUCKETS`] tier.
#[must_use]
pub fn quantize_icon_px(logical_dip: f32, dpi: f32) -> u32 {
    if !logical_dip.is_finite() || logical_dip <= 0.0 || !dpi.is_finite() || dpi <= 0.0 {
        return 32;
    }
    let raw = (logical_dip * (dpi / 96.0)).round().max(1.0) as u32;
    for &bucket in ICON_PX_BUCKETS {
        if bucket >= raw {
            return bucket;
        }
    }
    256
}

/// Cache key combining rename-resilient file identity, physical pixel bucket, and extraction mode.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconCacheKey {
    /// Stable file-ID or canonical path fallback.
    pub source: IconSourceKey,
    /// Quantized physical pixel size (`quantize_icon_px`).
    pub target_px: u32,
    /// Extraction mode (`IconOrThumbnail`, `IconOnly`, `ThumbnailOnly`).
    pub kind: IconRequestKind,
}

/// Capacity bounds for both CPU pixel storage and GPU bitmap residency in [`IconCache`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconCacheConfig {
    /// Maximum cumulative CPU pixel bytes retained in the cache.
    pub max_bytes: usize,
    /// Maximum number of CPU entries retained in the cache.
    pub max_entries: usize,
    /// Maximum cumulative GPU bitmap bytes uploaded concurrently.
    pub max_gpu_bytes: usize,
    /// Maximum active GPU `BitmapId` handles resident concurrently.
    pub max_gpu_entries: usize,
}

impl Default for IconCacheConfig {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_ICON_CACHE_MAX_BYTES,
            max_entries: DEFAULT_ICON_CACHE_MAX_ENTRIES,
            max_gpu_bytes: DEFAULT_GPU_BITMAP_MAX_BYTES,
            max_gpu_entries: DEFAULT_GPU_BITMAP_MAX_ENTRIES,
        }
    }
}

pub(crate) struct GpuResident {
    pub(crate) id: BitmapId,
    pub(crate) epoch: u64,
    pub(crate) byte_len: usize,
    pub(crate) prev: Option<usize>,
    pub(crate) next: Option<usize>,
}

pub(crate) struct LruSlot {
    pub(crate) key: IconCacheKey,
    pub(crate) bitmap: DecodedBitmap,
    pub(crate) gpu: Option<GpuResident>,
    pub(crate) content_stamp: Option<(u64, u64)>,
    pub(crate) prev: Option<usize>,
    pub(crate) next: Option<usize>,
}

/// O(1) bounded two-tier LRU cache decoupling CPU pixel buffers from GPU [`BitmapId`] residency.
pub struct IconCache {
    pub(crate) config: IconCacheConfig,
    pub(crate) slots: Vec<Option<LruSlot>>,
    pub(crate) free_slots: Vec<usize>,
    pub(crate) index: HashMap<IconCacheKey, usize>,
    pub(crate) head: Option<usize>,
    pub(crate) tail: Option<usize>,
    pub(crate) total_bytes: usize,
    pub(crate) evictions: u64,
    pub(crate) gpu_head: Option<usize>,
    pub(crate) gpu_tail: Option<usize>,
    pub(crate) gpu_count: usize,
    pub(crate) gpu_bytes: usize,
    pub(crate) gpu_evictions: u64,
    pub(crate) live_gpu_ids: HashMap<BitmapId, (u64, usize)>,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new(IconCacheConfig::default())
    }
}

impl IconCache {
    /// Creates an empty [`IconCache`] bounded by `config`.
    #[must_use]
    pub fn new(config: IconCacheConfig) -> Self {
        Self {
            config,
            slots: Vec::new(),
            free_slots: Vec::new(),
            index: HashMap::new(),
            head: None,
            tail: None,
            total_bytes: 0,
            evictions: 0,
            gpu_head: None,
            gpu_tail: None,
            gpu_count: 0,
            gpu_bytes: 0,
            gpu_evictions: 0,
            live_gpu_ids: HashMap::new(),
        }
    }

    /// Returns the active CPU entry count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// Returns `true` when no CPU entries are cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Returns cumulative CPU pixel bytes currently stored in the cache.
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Returns cumulative number of CPU LRU evictions performed.
    #[must_use]
    pub const fn evictions(&self) -> u64 {
        self.evictions
    }

    /// Returns the number of currently resident GPU bitmaps.
    #[must_use]
    pub const fn gpu_len(&self) -> usize {
        self.gpu_count
    }

    /// Returns cumulative GPU bitmap bytes currently resident.
    #[must_use]
    pub const fn gpu_bytes(&self) -> usize {
        self.gpu_bytes
    }

    /// Returns cumulative number of GPU-only LRU evictions performed.
    #[must_use]
    pub const fn gpu_evictions(&self) -> u64 {
        self.gpu_evictions
    }

    /// Returns `true` if `key` is currently cached in CPU storage.
    #[must_use]
    pub fn contains(&self, key: &IconCacheKey) -> bool {
        self.index.contains_key(key)
    }

    /// Returns `true` if `id` is currently GPU-resident at `current_epoch`.
    #[must_use]
    pub fn contains_gpu_bitmap_id(&self, id: BitmapId, current_epoch: u64) -> bool {
        self.live_gpu_ids
            .get(&id)
            .is_some_and(|&(ep, _)| ep == current_epoch)
    }

    /// Looks up `key`, promotes it, and lazily uploads (or re-uploads after device loss) to GPU.
    pub fn get_bitmap(
        &mut self,
        key: &IconCacheKey,
        renderer: &mut impl RendererBackend,
    ) -> Result<Option<BitmapId>, UiError> {
        let Some(&idx) = self.index.get(key) else {
            return Ok(None);
        };
        self.touch_to_head(idx);
        let current_epoch = renderer.bitmap_epoch();
        if let Some(id) = self.reuse_valid_gpu(idx, current_epoch) {
            return Ok(Some(id));
        }
        self.release_slot_gpu(idx, renderer, false);
        let byte_len = self
            .slots
            .get(idx)
            .and_then(Option::as_ref)
            .map_or(0, |s| s.bitmap.byte_len());
        if self.config.max_gpu_entries == 0 || byte_len > self.config.max_gpu_bytes {
            return Err(UiError::InvalidMetric("icon exceeds GPU cache budget"));
        }
        self.evict_gpu_until_fits(byte_len, renderer);
        let gpu_id = {
            let Some(slot) = self.slots.get(idx).and_then(Option::as_ref) else {
                return Ok(None);
            };
            crate::icon_cache_gpu::upload_decoded(renderer, &slot.bitmap)?
        };
        self.attach_gpu_to_slot(idx, gpu_id, renderer.bitmap_epoch(), byte_len);
        Ok(Some(gpu_id))
    }

    /// Inserts or replaces `key` in CPU storage and uploads it to GPU within the GPU budget.
    pub fn insert(
        &mut self,
        key: IconCacheKey,
        bitmap: DecodedBitmap,
        content_stamp: Option<(u64, u64)>,
        renderer: &mut impl RendererBackend,
    ) -> Result<BitmapId, UiError> {
        let new_bytes = self.validate_incoming(&bitmap, true)?;
        if let Some(old_idx) = self.index.get(&key).copied() {
            self.remove_slot(old_idx, renderer);
        }
        self.evict_until_fits(new_bytes, renderer);
        self.evict_gpu_until_fits(new_bytes, renderer);
        let gpu_id = crate::icon_cache_gpu::upload_decoded(renderer, &bitmap)?;

        let gpu_epoch = renderer.bitmap_epoch();
        let slot = LruSlot {
            key: key.clone(),
            bitmap,
            gpu: None,
            content_stamp,
            prev: None,
            next: None,
        };
        let idx = self.alloc_slot(slot);
        self.index.insert(key, idx);
        self.push_front(idx);
        self.total_bytes = self.total_bytes.saturating_add(new_bytes);
        self.attach_gpu_to_slot(idx, gpu_id, gpu_epoch, new_bytes);
        Ok(gpu_id)
    }

    /// Inserts or replaces `key` in CPU storage only, deferring GPU upload until [`Self::get_bitmap`].
    pub fn insert_cpu_only(
        &mut self,
        key: IconCacheKey,
        bitmap: DecodedBitmap,
        content_stamp: Option<(u64, u64)>,
        renderer: &mut impl RendererBackend,
    ) -> Result<(), UiError> {
        let new_bytes = self.validate_incoming(&bitmap, false)?;
        if let Some(old_idx) = self.index.get(&key).copied() {
            self.remove_slot(old_idx, renderer);
        }
        self.evict_until_fits(new_bytes, renderer);
        let slot = LruSlot {
            key: key.clone(),
            bitmap,
            gpu: None,
            content_stamp,
            prev: None,
            next: None,
        };
        let idx = self.alloc_slot(slot);
        self.index.insert(key, idx);
        self.push_front(idx);
        self.total_bytes = self.total_bytes.saturating_add(new_bytes);
        Ok(())
    }

    /// Removes `key` and destroys its GPU bitmap if its `content_stamp` differs from `stamp`.
    pub fn invalidate_if_stale(
        &mut self,
        key: &IconCacheKey,
        stamp: Option<(u64, u64)>,
        renderer: &mut impl RendererBackend,
    ) -> bool {
        let Some(&idx) = self.index.get(key) else {
            return false;
        };
        let stale = self
            .slots
            .get(idx)
            .and_then(Option::as_ref)
            .is_some_and(|s| s.content_stamp != stamp);
        if stale {
            self.remove_slot(idx, renderer);
        }
        stale
    }

    /// Evicts every cached entry and destroys all corresponding GPU bitmaps.
    pub fn clear(&mut self, renderer: &mut impl RendererBackend) {
        while let Some(tail) = self.tail {
            self.remove_slot(tail, renderer);
        }
    }

    fn validate_incoming(&self, bitmap: &DecodedBitmap, need_gpu: bool) -> Result<usize, UiError> {
        if !bitmap.is_valid_premultiplied() {
            return Err(UiError::InvalidMetric("invalid premultiplied icon bitmap"));
        }
        let new_bytes = bitmap.byte_len();
        if self.config.max_entries == 0 || new_bytes > self.config.max_bytes {
            return Err(UiError::InvalidMetric("icon exceeds cache capacity bounds"));
        }
        if need_gpu && (self.config.max_gpu_entries == 0 || new_bytes > self.config.max_gpu_bytes) {
            return Err(UiError::InvalidMetric("icon exceeds GPU cache budget"));
        }
        Ok(new_bytes)
    }

    fn evict_until_fits(&mut self, incoming_bytes: usize, renderer: &mut impl RendererBackend) {
        while !self.index.is_empty()
            && (self.index.len() >= self.config.max_entries
                || self.total_bytes.saturating_add(incoming_bytes) > self.config.max_bytes)
        {
            let Some(tail_idx) = self.tail else {
                break;
            };
            self.remove_slot(tail_idx, renderer);
            self.evictions = self.evictions.saturating_add(1);
        }
    }

    fn remove_slot(&mut self, idx: usize, renderer: &mut impl RendererBackend) {
        self.release_slot_gpu(idx, renderer, false);
        self.unlink(idx);
        if let Some(slot) = self.slots.get_mut(idx).and_then(Option::take) {
            self.index.remove(&slot.key);
            self.total_bytes = self.total_bytes.saturating_sub(slot.bitmap.byte_len());
            self.free_slots.push(idx);
        }
    }

    fn alloc_slot(&mut self, slot: LruSlot) -> usize {
        if let Some(idx) = self.free_slots.pop() {
            self.slots[idx] = Some(slot);
            idx
        } else {
            let idx = self.slots.len();
            self.slots.push(Some(slot));
            idx
        }
    }
}

#[cfg(test)]
#[path = "icon_cache_tests.rs"]
mod tests;
