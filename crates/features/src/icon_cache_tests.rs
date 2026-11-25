use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use deskr_platform::{IconProvider, IconRequest, PlatformError};
use deskr_ui_kit::NoopRenderer;

use super::*;

fn make_key(id: u128, px: u32) -> IconCacheKey {
    IconCacheKey {
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id: id,
        },
        target_px: px,
        kind: IconRequestKind::IconOrThumbnail,
    }
}

fn make_bitmap(edge: u32, fill: u8) -> DecodedBitmap {
    let len = (edge as usize) * (edge as usize) * 4;
    DecodedBitmap {
        width: edge,
        height: edge,
        pixels: vec![fill; len],
        is_thumbnail: false,
    }
}

#[test]
fn quantizes_dpi_buckets_accurately() {
    assert_eq!(quantize_icon_px(32.0, 96.0), 32);
    assert_eq!(quantize_icon_px(32.0, 144.0), 48);
    assert_eq!(quantize_icon_px(32.0, 192.0), 64);
    assert_eq!(quantize_icon_px(48.0, 192.0), 96);
    assert_eq!(quantize_icon_px(48.0, 144.0), 72);
    assert_eq!(quantize_icon_px(f32::NAN, 96.0), 32);
}

#[test]
fn lru_evicts_by_entry_and_byte_bounds_in_lockstep_with_renderer() {
    let mut renderer = NoopRenderer::default();
    let mut cache = IconCache::new(IconCacheConfig {
        max_bytes: 2 * 4 * 4 * 4, // 128 bytes -> max 2 bitmaps of 4x4 (64 bytes each)
        max_entries: 4,
        ..IconCacheConfig::default()
    });

    let k1 = make_key(1, 32);
    let k2 = make_key(2, 32);
    let k3 = make_key(3, 32);
    assert!(
        cache
            .insert(k1.clone(), make_bitmap(4, 100), None, &mut renderer)
            .is_ok()
    );
    assert!(
        cache
            .insert(k2.clone(), make_bitmap(4, 120), None, &mut renderer)
            .is_ok()
    );
    // Touch k1 so k2 becomes LRU tail.
    assert!(matches!(cache.get_bitmap(&k1, &mut renderer), Ok(Some(_))));
    assert!(
        cache
            .insert(k3.clone(), make_bitmap(4, 140), None, &mut renderer)
            .is_ok()
    );

    assert_eq!(cache.len(), 2);
    assert_eq!(renderer.bitmap_count(), 2);
    assert!(cache.total_bytes() <= 128);
    assert_eq!(cache.evictions(), 1);
    assert!(cache.contains(&k1));
    assert!(!cache.contains(&k2));
    assert!(cache.contains(&k3));

    cache.clear(&mut renderer);
    assert!(cache.is_empty());
    assert_eq!(renderer.bitmap_count(), 0);
}

#[test]
fn epoch_bump_triggers_lazy_gpu_reupload() {
    let mut renderer = NoopRenderer::default();
    let mut cache = IconCache::default();
    let key = make_key(99, 48);
    let id_before = match cache.insert(
        key.clone(),
        make_bitmap(4, 200),
        Some((1, 2)),
        &mut renderer,
    ) {
        Ok(id) => id,
        Err(err) => panic!("insert failed: {err}"),
    };
    renderer.simulate_device_loss();
    assert_eq!(renderer.bitmap_count(), 0);

    let id_after = match cache.get_bitmap(&key, &mut renderer) {
        Ok(Some(id)) => id,
        other => panic!("expected re-uploaded BitmapId, got {other:?}"),
    };
    assert_ne!(id_before, id_after);
    assert_eq!(renderer.bitmap_count(), 1);
    assert!(cache.invalidate_if_stale(&key, Some((9, 2)), &mut renderer));
    assert_eq!(renderer.bitmap_count(), 0);
}

struct MockProvider {
    calls: AtomicUsize,
    gate: Option<Arc<Barrier>>,
}

impl IconProvider for MockProvider {
    fn resolve_source_key(&self, path: &Path) -> Result<IconSourceKey, PlatformError> {
        Ok(IconSourceKey::Path(path.to_string_lossy().into_owned()))
    }

    fn extract_icon(&self, req: &IconRequest) -> Result<DecodedBitmap, PlatformError> {
        if let Some(b) = &self.gate {
            b.wait();
        }
        self.calls.fetch_add(1, Ordering::Relaxed);
        Ok(make_bitmap(req.target_px.min(16), 180))
    }
}

#[test]
fn worker_pool_deduplicates_in_flight_keys_and_fires_wakeup() {
    let barrier = Arc::new(Barrier::new(2));
    let provider = Arc::new(MockProvider {
        calls: AtomicUsize::new(0),
        gate: Some(Arc::clone(&barrier)),
    });
    let wakeups = Arc::new(AtomicUsize::new(0));
    let wake_clone = Arc::clone(&wakeups);
    let pool = IconWorkerPool::new(
        provider.clone(),
        1,
        16,
        Some(Arc::new(move || {
            wake_clone.fetch_add(1, Ordering::Relaxed);
        })),
    );
    let key = make_key(7, 48);
    let req = IconRequest {
        path: PathBuf::from("mock.txt"),
        source_hint: Some(key.source.clone()),
        target_px: 48,
        kind: IconRequestKind::IconOrThumbnail,
        crop_square: false,
    };
    assert!(pool.submit(key.clone(), req.clone(), None));
    assert!(!pool.submit(key, req, None));
    barrier.wait();

    for _ in 0..50 {
        if wakeups.load(Ordering::Relaxed) >= 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let done = pool.drain_completed(8);
    assert_eq!(done.len(), 1);
    assert_eq!(provider.calls.load(Ordering::Relaxed), 1);
    pool.shutdown();
}

#[test]
fn insert_enforces_bounds_and_preserves_cache_on_invalid_or_oversized_bitmap() {
    let mut renderer = NoopRenderer::default();
    let k_valid = make_key(1, 32);
    let k_big = make_key(2, 32);
    let k_bad = make_key(3, 32);

    let mut zero_cap = IconCache::new(IconCacheConfig {
        max_bytes: 1024,
        max_entries: 0,
        ..IconCacheConfig::default()
    });
    assert!(
        zero_cap
            .insert(k_valid.clone(), make_bitmap(4, 100), None, &mut renderer)
            .is_err()
    );
    assert!(zero_cap.is_empty());
    assert_eq!(renderer.bitmap_count(), 0);

    let mut cache = IconCache::new(IconCacheConfig {
        max_bytes: 100,
        max_entries: 4,
        ..IconCacheConfig::default()
    });
    assert!(
        cache
            .insert(k_valid.clone(), make_bitmap(4, 100), None, &mut renderer)
            .is_ok()
    );
    // Oversized (8x8 = 256 bytes > max_bytes=100) must fail without evicting k_valid.
    assert!(
        cache
            .insert(k_big, make_bitmap(8, 120), None, &mut renderer)
            .is_err()
    );
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.total_bytes(), 64);
    assert_eq!(renderer.bitmap_count(), 1);
    assert!(cache.contains(&k_valid));

    // Invalid 0x0 bitmap must fail without evicting k_valid.
    let zero_bmp = DecodedBitmap {
        width: 0,
        height: 0,
        pixels: Vec::new(),
        is_thumbnail: false,
    };
    assert!(cache.insert(k_bad, zero_bmp, None, &mut renderer).is_err());
    assert_eq!(cache.len(), 1);
    assert_eq!(renderer.bitmap_count(), 1);
    assert!(cache.contains(&k_valid));
}

#[test]
fn dropping_worker_pool_without_shutdown_joins_worker_threads() {
    struct DropCounterProvider {
        live: Arc<AtomicUsize>,
    }
    impl Drop for DropCounterProvider {
        fn drop(&mut self) {
            self.live.fetch_sub(1, Ordering::SeqCst);
        }
    }
    impl IconProvider for DropCounterProvider {
        fn resolve_source_key(&self, path: &Path) -> Result<IconSourceKey, PlatformError> {
            Ok(IconSourceKey::Path(path.to_string_lossy().into_owned()))
        }
        fn extract_icon(&self, req: &IconRequest) -> Result<DecodedBitmap, PlatformError> {
            std::thread::sleep(Duration::from_millis(20));
            Ok(make_bitmap(req.target_px.min(8), 180))
        }
    }

    let live = Arc::new(AtomicUsize::new(1));
    let provider: Arc<dyn IconProvider> = Arc::new(DropCounterProvider {
        live: Arc::clone(&live),
    });
    let pool = IconWorkerPool::new(provider, 1, 8, None);
    for idx in 0..3u128 {
        let key = make_key(idx + 10, 32);
        let req = IconRequest {
            path: PathBuf::from(format!("item_{idx}.txt")),
            source_hint: Some(key.source.clone()),
            target_px: 32,
            kind: IconRequestKind::IconOrThumbnail,
            crop_square: false,
        };
        assert!(pool.submit(key, req, None));
    }
    drop(pool);
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

#[test]
fn gpu_budget_evicts_gpu_bitmaps_independently_while_retaining_cpu_entries() {
    let mut renderer = NoopRenderer::default();
    let mut cache = IconCache::new(IconCacheConfig {
        max_bytes: 1024,
        max_entries: 8,
        max_gpu_bytes: 3 * 64, // 3 bitmaps of 4x4 (64 bytes each)
        max_gpu_entries: 3,
    });

    for id in 1..=6u128 {
        assert!(
            cache
                .insert(make_key(id, 32), make_bitmap(4, 100), None, &mut renderer)
                .is_ok()
        );
    }
    assert_eq!(cache.len(), 6);
    assert_eq!(cache.evictions(), 0);
    assert_eq!(cache.gpu_len(), 3);
    assert_eq!(cache.gpu_bytes(), 3 * 64);
    assert_eq!(cache.gpu_evictions(), 3);
    assert_eq!(renderer.bitmap_count(), 3);

    // Fetching a CPU-resident, GPU-evicted key lazily re-uploads without losing CPU count.
    let evicted_key = make_key(1, 32);
    assert!(matches!(
        cache.get_bitmap(&evicted_key, &mut renderer),
        Ok(Some(_))
    ));
    assert_eq!(cache.len(), 6);
    assert_eq!(cache.gpu_len(), 3);
    assert_eq!(renderer.bitmap_count(), 3);
    assert_eq!(cache.gpu_evictions(), 4);

    // Lazy CPU-only insert allocates 0 GPU bitmaps until visible viewport requests it.
    let lazy_key = make_key(7, 32);
    assert!(
        cache
            .insert_cpu_only(lazy_key.clone(), make_bitmap(4, 120), None, &mut renderer)
            .is_ok()
    );
    assert_eq!(cache.len(), 7);
    assert_eq!(renderer.bitmap_count(), 3);
    assert!(matches!(
        cache.get_bitmap(&lazy_key, &mut renderer),
        Ok(Some(_))
    ));
    assert_eq!(renderer.bitmap_count(), 3);
}

#[test]
fn insert_evicts_gpu_before_upload_so_live_gpu_count_never_exceeds_budget() {
    use deskr_ui_kit::{BitmapUpload, FrameScene, FrameStats, NativeSurfaceHandle, SurfaceConfig};

    struct PeakTracker {
        inner: NoopRenderer,
        peak_bitmaps: usize,
    }
    impl RendererBackend for PeakTracker {
        fn backend_name(&self) -> &'static str {
            self.inner.backend_name()
        }
        fn create_surface(
            &mut self,
            h: NativeSurfaceHandle,
            c: SurfaceConfig,
        ) -> Result<u64, UiError> {
            self.inner.create_surface(h, c)
        }
        fn resize_surface(&mut self, s: u64, w: u32, h: u32, d: f32) -> Result<(), UiError> {
            self.inner.resize_surface(s, w, h, d)
        }
        fn render_frame(&mut self, s: u64, scene: &FrameScene) -> Result<FrameStats, UiError> {
            self.inner.render_frame(s, scene)
        }
        fn destroy_surface(&mut self, s: u64) -> Result<(), UiError> {
            self.inner.destroy_surface(s)
        }
        fn upload_bitmap(&mut self, upload: BitmapUpload<'_>) -> Result<BitmapId, UiError> {
            let id = self.inner.upload_bitmap(upload)?;
            self.peak_bitmaps = self.peak_bitmaps.max(self.inner.bitmap_count());
            Ok(id)
        }
        fn destroy_bitmap(&mut self, bitmap: BitmapId) -> Result<(), UiError> {
            self.inner.destroy_bitmap(bitmap)
        }
        fn bitmap_epoch(&self) -> u64 {
            self.inner.bitmap_epoch()
        }
    }

    let mut renderer = PeakTracker {
        inner: NoopRenderer::default(),
        peak_bitmaps: 0,
    };
    let mut cache = IconCache::default();
    for id in 1..=300u128 {
        assert!(
            cache
                .insert(make_key(id, 32), make_bitmap(4, 100), None, &mut renderer)
                .is_ok()
        );
    }
    assert!(renderer.peak_bitmaps <= DEFAULT_GPU_BITMAP_MAX_ENTRIES);
    assert_eq!(cache.gpu_len(), DEFAULT_GPU_BITMAP_MAX_ENTRIES);
    assert_eq!(cache.len(), 300);
}
