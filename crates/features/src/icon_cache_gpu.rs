//! Independent GPU bitmap LRU residency helpers for [`IconCache`].

use std::collections::HashSet;

use deskr_platform::DecodedBitmap;
use deskr_ui_kit::{BitmapId, BitmapPixelFormat, BitmapUpload, RendererBackend, UiError};

use crate::icon_cache::{GpuResident, IconCache, IconCacheKey};

impl IconCache {
    pub(crate) fn touch_to_head(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        self.unlink(idx);
        self.push_front(idx);
    }

    pub(crate) fn push_front(&mut self, idx: usize) {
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

    pub(crate) fn unlink(&mut self, idx: usize) {
        let Some(s) = self.slots.get(idx).and_then(Option::as_ref) else {
            return;
        };
        let (prev, next) = (s.prev, s.next);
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

    pub(crate) fn reuse_valid_gpu(&mut self, idx: usize, current_epoch: u64) -> Option<BitmapId> {
        let gpu_id = {
            let slot = self.slots.get(idx).and_then(Option::as_ref)?;
            let gpu = slot.gpu.as_ref()?;
            if gpu.epoch != current_epoch {
                return None;
            }
            gpu.id
        };
        self.touch_gpu_to_head(idx);
        Some(gpu_id)
    }

    pub(crate) fn evict_gpu_until_fits(
        &mut self,
        incoming_bytes: usize,
        renderer: &mut impl RendererBackend,
    ) {
        while self.gpu_count > 0
            && (self.gpu_count >= self.config.max_gpu_entries
                || self.gpu_bytes.saturating_add(incoming_bytes) > self.config.max_gpu_bytes)
        {
            let Some(tail_idx) = self.gpu_tail else {
                break;
            };
            self.release_slot_gpu(tail_idx, renderer, true);
        }
    }

    pub(crate) fn attach_gpu_to_slot(
        &mut self,
        idx: usize,
        id: BitmapId,
        epoch: u64,
        byte_len: usize,
    ) {
        if let Some(slot) = self.slots.get_mut(idx).and_then(Option::as_mut) {
            slot.gpu = Some(GpuResident {
                id,
                epoch,
                byte_len,
                prev: None,
                next: None,
            });
            self.gpu_count = self.gpu_count.saturating_add(1);
            self.gpu_bytes = self.gpu_bytes.saturating_add(byte_len);
            self.live_gpu_ids.insert(id, (epoch, idx));
            self.push_gpu_front(idx);
        }
    }

    pub(crate) fn release_slot_gpu(
        &mut self,
        idx: usize,
        renderer: &mut impl RendererBackend,
        count_eviction: bool,
    ) {
        self.unlink_gpu(idx);
        if let Some(slot) = self.slots.get_mut(idx).and_then(Option::as_mut)
            && let Some(gpu) = slot.gpu.take()
        {
            self.live_gpu_ids.remove(&gpu.id);
            self.gpu_count = self.gpu_count.saturating_sub(1);
            self.gpu_bytes = self.gpu_bytes.saturating_sub(gpu.byte_len);
            if gpu.epoch == renderer.bitmap_epoch() {
                let _ = renderer.destroy_bitmap(gpu.id);
            }
            if count_eviction {
                self.gpu_evictions = self.gpu_evictions.saturating_add(1);
            }
        }
    }

    pub(crate) fn reuse_gpu_bitmap(
        &mut self,
        key: &IconCacheKey,
        current_epoch: u64,
    ) -> Option<BitmapId> {
        let &idx = self.index.get(key)?;
        let gpu_id = self.reuse_valid_gpu(idx, current_epoch)?;
        self.touch_to_head(idx);
        Some(gpu_id)
    }

    pub(crate) fn touch_gpu_bitmap_id(&mut self, id: BitmapId, current_epoch: u64) -> bool {
        let Some(&(ep, idx)) = self.live_gpu_ids.get(&id) else {
            return false;
        };
        if ep != current_epoch {
            return false;
        }
        self.touch_gpu_to_head(idx);
        true
    }

    pub(crate) fn cpu_bitmap_byte_len(&self, key: &IconCacheKey) -> Option<usize> {
        let &idx = self.index.get(key)?;
        self.slots
            .get(idx)
            .and_then(Option::as_ref)
            .map(|s| s.bitmap.byte_len())
    }

    pub(crate) fn would_evict_pinned_gpu(
        &self,
        key: &IconCacheKey,
        incoming_bytes: usize,
        pinned: &HashSet<BitmapId>,
    ) -> bool {
        if pinned.is_empty()
            || self.config.max_gpu_entries == 0
            || incoming_bytes > self.config.max_gpu_bytes
        {
            return false;
        }
        let self_idx = self.index.get(key).copied();
        let self_gpu = self_idx
            .and_then(|i| self.slots.get(i).and_then(Option::as_ref))
            .and_then(|s| s.gpu.as_ref());
        let mut sim_count = self
            .gpu_count
            .saturating_sub(usize::from(self_gpu.is_some()));
        let mut sim_bytes = self
            .gpu_bytes
            .saturating_sub(self_gpu.map_or(0, |g| g.byte_len));
        let mut cur = self.gpu_tail;
        while sim_count > 0
            && (sim_count >= self.config.max_gpu_entries
                || sim_bytes.saturating_add(incoming_bytes) > self.config.max_gpu_bytes)
        {
            let Some(idx) = cur else {
                break;
            };
            let Some(gpu) = self
                .slots
                .get(idx)
                .and_then(Option::as_ref)
                .and_then(|s| s.gpu.as_ref())
            else {
                break;
            };
            if Some(idx) != self_idx {
                if pinned.contains(&gpu.id) {
                    return true;
                }
                sim_count = sim_count.saturating_sub(1);
                sim_bytes = sim_bytes.saturating_sub(gpu.byte_len);
            }
            cur = gpu.prev;
        }
        false
    }

    fn touch_gpu_to_head(&mut self, idx: usize) {
        if self.gpu_head == Some(idx) {
            return;
        }
        self.unlink_gpu(idx);
        self.push_gpu_front(idx);
    }

    fn push_gpu_front(&mut self, idx: usize) {
        let old_head = self.gpu_head;
        if let Some(slot) = self.slots.get_mut(idx).and_then(Option::as_mut)
            && let Some(gpu) = slot.gpu.as_mut()
        {
            gpu.prev = None;
            gpu.next = old_head;
        }
        if let Some(h) = old_head
            && let Some(head_slot) = self.slots.get_mut(h).and_then(Option::as_mut)
            && let Some(head_gpu) = head_slot.gpu.as_mut()
        {
            head_gpu.prev = Some(idx);
        }
        self.gpu_head = Some(idx);
        if self.gpu_tail.is_none() {
            self.gpu_tail = Some(idx);
        }
    }

    fn unlink_gpu(&mut self, idx: usize) {
        let Some((prev, next)) = self
            .slots
            .get(idx)
            .and_then(Option::as_ref)
            .and_then(|s| s.gpu.as_ref())
            .map(|g| (g.prev, g.next))
        else {
            return;
        };
        if let Some(p) = prev {
            if let Some(ps) = self.slots.get_mut(p).and_then(Option::as_mut)
                && let Some(pg) = ps.gpu.as_mut()
            {
                pg.next = next;
            }
        } else {
            self.gpu_head = next;
        }
        if let Some(n) = next {
            if let Some(ns) = self.slots.get_mut(n).and_then(Option::as_mut)
                && let Some(ng) = ns.gpu.as_mut()
            {
                ng.prev = prev;
            }
        } else {
            self.gpu_tail = prev;
        }
        if let Some(s) = self.slots.get_mut(idx).and_then(Option::as_mut)
            && let Some(g) = s.gpu.as_mut()
        {
            g.prev = None;
            g.next = None;
        }
    }
}

pub(crate) fn upload_decoded(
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
