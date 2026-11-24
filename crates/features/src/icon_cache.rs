//! Bounded O(1) LRU icon cache and DPI bucket quantization.

use std::collections::HashMap;

use deskr_platform::{DecodedBitmap, IconRequestKind, IconSourceKey};
use deskr_ui_kit::{BitmapId, BitmapPixelFormat, BitmapUpload, RendererBackend, UiError};

pub use crate::icon_worker::{CompletedIcon, IconWorkerPool};

/// Default CPU pixel cache ceiling (`8 MiB`, keeping boxes-only RSS well below `30 MB`).
pub const DEFAULT_ICON_CACHE_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Default maximum resident icon/thumbnail entries in [`IconCache`].
pub const DEFAULT_ICON_CACHE_MAX_ENTRIES: usize = 512;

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

/// Capacity bounds for [`IconCache`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconCacheConfig {
    /// Maximum cumulative CPU pixel bytes retained in the cache.
    pub max_bytes: usize,
    /// Maximum number of entries retained in the cache.
    pub max_entries: usize,
}

impl Default for IconCacheConfig {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_ICON_CACHE_MAX_BYTES,
            max_entries: DEFAULT_ICON_CACHE_MAX_ENTRIES,
        }
    }
}

struct LruSlot {
    key: IconCacheKey,
    bitmap: DecodedBitmap,
    gpu_id: BitmapId,
    gpu_epoch: u64,
    content_stamp: Option<(u64, u64)>,
    prev: Option<usize>,
    next: Option<usize>,
}

/// O(1) bounded LRU cache synchronizing CPU icon buffers with GPU [`BitmapId`] handles.
pub struct IconCache {
    config: IconCacheConfig,
    slots: Vec<Option<LruSlot>>,
    free_slots: Vec<usize>,
    index: HashMap<IconCacheKey, usize>,
    head: Option<usize>,
    tail: Option<usize>,
    total_bytes: usize,
    evictions: u64,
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
        }
    }

    /// Returns the active entry count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// Returns `true` when no icons are cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Returns cumulative CPU pixel bytes currently stored in the cache.
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Returns cumulative number of LRU evictions performed.
    #[must_use]
    pub const fn evictions(&self) -> u64 {
        self.evictions
    }

    /// Returns `true` if `key` is currently cached.
    #[must_use]
    pub fn contains(&self, key: &IconCacheKey) -> bool {
        self.index.contains_key(key)
    }

    /// Looks up `key`, promotes it to MRU, and re-uploads to GPU if `bitmap_epoch` rotated.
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
        let Some(slot) = self.slots.get_mut(idx).and_then(Option::as_mut) else {
            return Ok(None);
        };
        if slot.gpu_epoch != current_epoch {
            slot.gpu_id = upload_decoded(renderer, &slot.bitmap)?;
            slot.gpu_epoch = renderer.bitmap_epoch();
        }
        Ok(Some(slot.gpu_id))
    }

    /// Inserts or replaces `key`, evicting LRU entries in lockstep with `renderer.destroy_bitmap`.
    pub fn insert(
        &mut self,
        key: IconCacheKey,
        bitmap: DecodedBitmap,
        content_stamp: Option<(u64, u64)>,
        renderer: &mut impl RendererBackend,
    ) -> Result<BitmapId, UiError> {
        if !bitmap.is_valid_premultiplied() {
            return Err(UiError::InvalidMetric("invalid premultiplied icon bitmap"));
        }
        let new_bytes = bitmap.byte_len();
        if self.config.max_entries == 0 || new_bytes > self.config.max_bytes {
            return Err(UiError::InvalidMetric("icon exceeds cache capacity bounds"));
        }
        let gpu_id = upload_decoded(renderer, &bitmap)?;
        if let Some(old_idx) = self.index.get(&key).copied() {
            self.remove_slot(old_idx, renderer);
        }
        self.evict_until_fits(new_bytes, renderer);

        let gpu_epoch = renderer.bitmap_epoch();
        let slot = LruSlot {
            key: key.clone(),
            bitmap,
            gpu_id,
            gpu_epoch,
            content_stamp,
            prev: None,
            next: None,
        };
        let idx = self.alloc_slot(slot);
        self.index.insert(key, idx);
        self.push_front(idx);
        self.total_bytes = self.total_bytes.saturating_add(new_bytes);
        Ok(gpu_id)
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
        self.unlink(idx);
        if let Some(slot) = self.slots.get_mut(idx).and_then(Option::take) {
            self.index.remove(&slot.key);
            self.total_bytes = self.total_bytes.saturating_sub(slot.bitmap.byte_len());
            if slot.gpu_epoch == renderer.bitmap_epoch() {
                let _ = renderer.destroy_bitmap(slot.gpu_id);
            }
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

    fn touch_to_head(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        self.unlink(idx);
        self.push_front(idx);
    }

    fn push_front(&mut self, idx: usize) {
        let old_head = self.head;
        if let Some(slot) = self.slots.get_mut(idx).and_then(Option::as_mut) {
            slot.prev = None;
            slot.next = old_head;
        }
        if let Some(h) = old_head
            && let Some(head_slot) = self.slots.get_mut(h).and_then(Option::as_mut)
        {
            head_slot.prev = Some(idx);
        }
        self.head = Some(idx);
        if self.tail.is_none() {
            self.tail = Some(idx);
        }
    }

    fn unlink(&mut self, idx: usize) {
        let (prev, next) = match self.slots.get(idx).and_then(Option::as_ref) {
            Some(s) => (s.prev, s.next),
            None => return,
        };
        if let Some(p) = prev {
            if let Some(ps) = self.slots.get_mut(p).and_then(Option::as_mut) {
                ps.next = next;
            }
        } else {
            self.head = next;
        }
        if let Some(n) = next {
            if let Some(ns) = self.slots.get_mut(n).and_then(Option::as_mut) {
                ns.prev = prev;
            }
        } else {
            self.tail = prev;
        }
        if let Some(s) = self.slots.get_mut(idx).and_then(Option::as_mut) {
            s.prev = None;
            s.next = None;
        }
    }
}

fn upload_decoded(
    renderer: &mut impl RendererBackend,
    bitmap: &DecodedBitmap,
) -> Result<BitmapId, UiError> {
    let stride = bitmap
        .width
        .checked_mul(4)
        .ok_or(UiError::InvalidMetric("bitmap stride overflow"))?;
    renderer.upload_bitmap(BitmapUpload {
        width: bitmap.width,
        height: bitmap.height,
        stride,
        format: BitmapPixelFormat::Bgra8Premul,
        dpi: 96.0,
        pixels: &bitmap.pixels,
    })
}

#[cfg(test)]
#[path = "icon_cache_tests.rs"]
mod tests;
