//! Reconfiguration, invalidation, and `redb` index export helpers for [`IconCache`].

use deskr_core::IconSourceKey;
use deskr_platform::IconRequestKind;
use deskr_ui_kit::RendererBackend;

use crate::icon_cache::{IconCache, IconCacheConfig, IconCacheKey};
use crate::store::IconCacheIndexEntry;

impl IconCache {
    /// Applies updated CPU/GPU budget limits on hot-reload and evicts any excess entries cleanly.
    pub fn reconfigure(&mut self, config: IconCacheConfig, renderer: &mut impl RendererBackend) {
        self.config = config;
        while self.gpu_count > self.config.max_gpu_entries
            || self.gpu_bytes > self.config.max_gpu_bytes
        {
            let Some(tail_idx) = self.gpu_tail else {
                break;
            };
            self.release_slot_gpu(tail_idx, renderer, true);
        }
        while !self.index.is_empty()
            && (self.index.len() > self.config.max_entries
                || self.total_bytes > self.config.max_bytes)
        {
            let Some(tail_idx) = self.tail else {
                break;
            };
            self.remove_slot_public(tail_idx, renderer);
        }
    }

    /// Invalidates all cached DPI/kind entries matching `source` without leaking GPU bitmaps.
    pub fn invalidate_source(
        &mut self,
        source: &IconSourceKey,
        renderer: &mut impl RendererBackend,
    ) -> usize {
        let keys: Vec<IconCacheKey> = self
            .index
            .keys()
            .filter(|k| &k.source == source)
            .cloned()
            .collect();
        let count = keys.len();
        for key in keys {
            if let Some(idx) = self.index.get(&key).copied() {
                self.remove_slot_public(idx, renderer);
            }
        }
        count
    }

    /// Invalidates every cached icon (`"Refresh icons"`), destroying all GPU bitmaps cleanly.
    pub fn invalidate_all(&mut self, renderer: &mut impl RendererBackend) {
        self.clear(renderer);
    }

    /// Exports bounded cache metadata entries in MRU-to-LRU order for debounced `redb` sync.
    #[must_use]
    pub fn export_index_entries(&self, now_epoch_secs: u64) -> Vec<IconCacheIndexEntry> {
        let mut out = Vec::with_capacity(self.index.len());
        let mut cur = self.head;
        let mut rank = 0u64;
        while let Some(idx) = cur {
            let Some(slot) = self.slots.get(idx).and_then(Option::as_ref) else {
                break;
            };
            let kind_tag = match slot.key.kind {
                IconRequestKind::IconOrThumbnail => 0,
                IconRequestKind::IconOnly => 1,
                IconRequestKind::ThumbnailOnly => 2,
            };
            out.push(IconCacheIndexEntry {
                key_id: format_key_id(&slot.key),
                source: slot.key.source.clone(),
                target_px: slot.key.target_px,
                kind_tag,
                byte_len: slot.bitmap.byte_len(),
                last_used_epoch_secs: now_epoch_secs.saturating_sub(rank),
                content_stamp: slot.content_stamp,
            });
            rank = rank.saturating_add(1);
            cur = slot.next;
        }
        out
    }

    fn remove_slot_public(&mut self, idx: usize, renderer: &mut impl RendererBackend) {
        self.release_slot_gpu(idx, renderer, false);
        self.unlink(idx);
        if let Some(slot) = self.slots.get_mut(idx).and_then(Option::take) {
            self.index.remove(&slot.key);
            self.total_bytes = self.total_bytes.saturating_sub(slot.bitmap.byte_len());
            self.free_slots.push(idx);
        }
    }
}

fn format_key_id(key: &IconCacheKey) -> String {
    let src = match &key.source {
        IconSourceKey::FileId {
            volume_serial,
            file_id,
        } => format!("fid:{volume_serial:x}:{file_id:x}"),
        IconSourceKey::Path(p) => format!("path:{p}"),
    };
    let kind = match key.kind {
        IconRequestKind::IconOrThumbnail => "auto",
        IconRequestKind::IconOnly => "icon",
        IconRequestKind::ThumbnailOnly => "thumb",
    };
    format!("{src}@{}#{kind}", key.target_px)
}
