use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deskr_core::WallpaperPosition;
use deskr_platform::DecodedBitmap;
use deskr_ui_kit::NoopRenderer;

use super::*;

struct MockQuery(Vec<MonitorWallpaperInfo>);

impl WallpaperQuery for MockQuery {
    fn query_monitor_wallpapers(&self) -> Result<Vec<MonitorWallpaperInfo>, PlatformError> {
        Ok(self.0.clone())
    }
}

struct MockCodec {
    decode_calls: AtomicUsize,
}

impl PreblurCodec for MockCodec {
    fn build_blurred_cache_png(&self, _spec: &PreblurJobSpec) -> Result<(), PlatformError> {
        Ok(())
    }

    fn decode_cached_png_bgra(&self, _png_path: &Path) -> Result<DecodedBitmap, PlatformError> {
        self.decode_calls.fetch_add(1, Ordering::Relaxed);
        Ok(DecodedBitmap {
            width: 480,
            height: 270,
            pixels: vec![128u8; 480 * 270 * 4],
            is_thumbnail: false,
        })
    }
}

struct MockLauncher {
    calls: AtomicUsize,
}

impl PreblurJobLauncher for MockLauncher {
    fn run_preblur_job(&self, manifest_path: &Path) -> Result<(), PlatformError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let raw = fs::read_to_string(manifest_path).expect("read manifest");
        let spec = PreblurJobSpec::from_json_str(&raw).expect("parse spec");
        fs::write(&spec.out_png_path, b"PNG_STUB").expect("write stub png");
        Ok(())
    }
}

#[test]
fn prune_enforces_entry_and_byte_caps_and_removes_tmp() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("deskr_prune_test_{}_{stamp}", std::process::id()));
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(dir.join("stale.png.tmp"), b"tmp").expect("tmp");
    for i in 0..5 {
        fs::write(dir.join(format!("0{i}.png")), vec![1u8; 100]).expect("png");
    }
    prune_preblur_cache_dir(&dir, 3, 250);
    assert!(!dir.join("stale.png.tmp").exists());
    let remaining: usize = fs::read_dir(&dir).expect("ls").count();
    assert_eq!(remaining, 2);
    let _ = fs::remove_dir_all(&dir);
}

fn sample_query(wall: std::path::PathBuf) -> MockQuery {
    MockQuery(vec![MonitorWallpaperInfo {
        monitor_id: "MON1".into(),
        bounds_px: RectI32 {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        image_path: Some(wall),
        mtime_epoch_secs: 10,
        file_size_bytes: 3,
        position: WallpaperPosition::Fill,
        bg_color_rgb: 0,
    }])
}

fn wait_for_drain(cache: &mut WallpaperBackdropCache) {
    for _ in 0..50 {
        if cache.drain_completed() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn backdrop_cache_spawns_worker_once_uploads_and_releases_on_idle_disable() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("deskr_blur_cache_{}_{stamp}", std::process::id()));
    let wall = dir.join("wall.jpg");
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(&wall, b"img").expect("wall");

    let launcher = Arc::new(MockLauncher {
        calls: AtomicUsize::new(0),
    });
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = Arc::clone(&wakes);
    let mut cache = WallpaperBackdropCache::new(
        dir.join("cache"),
        Some(launcher.clone()),
        Some(Arc::new(move || {
            wakes_cb.fetch_add(1, Ordering::Relaxed);
        })),
    );
    let query = sample_query(wall);
    let codec = MockCodec {
        decode_calls: AtomicUsize::new(0),
    };
    let mut renderer = NoopRenderer::default();
    let box_rect = RectI32 {
        x: 100,
        y: 100,
        width: 320,
        height: 240,
    };

    // First miss spawns worker asynchronously and returns None.
    assert!(
        cache
            .resolve_box_backdrop(&query, &codec, &mut renderer, box_rect, 1.0, 96, true)
            .is_none()
    );
    wait_for_drain(&mut cache);
    assert_eq!(launcher.calls.load(Ordering::Relaxed), 1);
    assert_eq!(wakes.load(Ordering::Relaxed), 1);

    // Second resolve decodes PNG and uploads 1 GPU bitmap; subsequent resolves reuse it.
    let view = cache
        .resolve_box_backdrop(&query, &codec, &mut renderer, box_rect, 0.5, 96, true)
        .expect("backdrop view");
    assert!((view.src.expect("src").height - 30.0).abs() < 0.5);
    assert_eq!(cache.gpu_bitmap_count(), 1);
    assert_eq!(codec.decode_calls.load(Ordering::Relaxed), 1);

    // Disabling glass releases GPU bitmap immediately (0 idle GPU memory).
    assert!(
        cache
            .resolve_box_backdrop(&query, &codec, &mut renderer, box_rect, 1.0, 96, false)
            .is_none()
    );
    assert_eq!(cache.gpu_bitmap_count(), 0);
    let _ = fs::remove_dir_all(&dir);
}

struct BarrierLauncher {
    tmp_ready: AtomicUsize,
    allow_finish: AtomicUsize,
    calls: AtomicUsize,
}

impl PreblurJobLauncher for BarrierLauncher {
    fn run_preblur_job(&self, manifest_path: &Path) -> Result<(), PlatformError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let raw = fs::read_to_string(manifest_path).expect("read manifest");
        let spec = PreblurJobSpec::from_json_str(&raw).expect("parse spec");
        let tmp = spec.out_png_path.with_extension("png.1234.tmp");
        fs::write(&tmp, b"PNG_TMP").expect("write tmp");
        if spec.monitor_bounds_px.x == 0 {
            self.tmp_ready.store(1, Ordering::SeqCst);
            for _ in 0..200 {
                if self.allow_finish.load(Ordering::SeqCst) == 1 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        fs::rename(&tmp, &spec.out_png_path).map_err(|e| {
            PlatformError::OperationFailed(format!("rename {} failed: {e}", tmp.display()))
        })?;
        Ok(())
    }
}

fn two_monitor_query(wall1: PathBuf, wall2: PathBuf) -> MockQuery {
    let base = MonitorWallpaperInfo {
        monitor_id: "MON1".into(),
        bounds_px: RectI32 {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        image_path: Some(wall1),
        mtime_epoch_secs: 10,
        file_size_bytes: 3,
        position: WallpaperPosition::Fill,
        bg_color_rgb: 0,
    };
    let mon2 = MonitorWallpaperInfo {
        monitor_id: "MON2".into(),
        bounds_px: RectI32 {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
        },
        image_path: Some(wall2),
        ..base.clone()
    };
    MockQuery(vec![base, mon2])
}

fn wait_for_atomic_flag(flag: &AtomicUsize) {
    for _ in 0..200 {
        if flag.load(Ordering::SeqCst) == 1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(flag.load(Ordering::SeqCst), 1);
}

fn wait_for_both_monitors(
    cache: &mut WallpaperBackdropCache,
    query: &MockQuery,
    codec: &MockCodec,
    renderer: &mut NoopRenderer,
    b1: RectI32,
    b2: RectI32,
) {
    for _ in 0..100 {
        cache.drain_completed();
        let ok1 = cache
            .resolve_box_backdrop(query, codec, renderer, b1, 1.0, 96, true)
            .is_some();
        let ok2 = cache
            .resolve_box_backdrop(query, codec, renderer, b2, 1.0, 96, true)
            .is_some();
        if ok1 && ok2 {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn setup_race_fixtures() -> (PathBuf, PathBuf, MockQuery) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("deskr_blur_race_{}_{stamp}", std::process::id()));
    let cache_dir = dir.join("cache");
    fs::create_dir_all(&cache_dir).expect("mkdir");
    let (w1, w2) = (dir.join("w1.jpg"), dir.join("w2.jpg"));
    fs::write(&w1, b"img1").expect("w1");
    fs::write(&w2, b"img2").expect("w2");
    (dir, cache_dir, two_monitor_query(w1, w2))
}

#[test]
fn second_monitor_submit_does_not_delete_first_monitor_active_tmp_file() {
    let (dir, cache_dir, query) = setup_race_fixtures();
    let launcher = Arc::new(BarrierLauncher {
        tmp_ready: AtomicUsize::new(0),
        allow_finish: AtomicUsize::new(0),
        calls: AtomicUsize::new(0),
    });
    let mut cache = WallpaperBackdropCache::new(cache_dir.clone(), Some(launcher.clone()), None);
    let codec = MockCodec {
        decode_calls: AtomicUsize::new(0),
    };
    let mut renderer = NoopRenderer::default();
    let b1 = RectI32 {
        x: 100,
        y: 100,
        width: 320,
        height: 240,
    };
    let b2 = RectI32 {
        x: 2020,
        y: 100,
        width: 320,
        height: 240,
    };

    assert!(
        cache
            .resolve_box_backdrop(&query, &codec, &mut renderer, b1, 1.0, 96, true)
            .is_none()
    );
    wait_for_atomic_flag(&launcher.tmp_ready);
    assert!(
        cache
            .resolve_box_backdrop(&query, &codec, &mut renderer, b2, 1.0, 96, true)
            .is_none()
    );

    let tmp_count = fs::read_dir(&cache_dir)
        .expect("ls")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(
        tmp_count, 1,
        "active .tmp file was deleted during M2 submit"
    );

    launcher.allow_finish.store(1, Ordering::SeqCst);
    wait_for_both_monitors(&mut cache, &query, &codec, &mut renderer, b1, b2);
    assert_eq!(cache.gpu_bitmap_count(), 2);
    assert_eq!(launcher.calls.load(Ordering::SeqCst), 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn compute_box_backdrop_view_clamps_partial_overhang_without_shifting_crop() {
    let mon = RectI32 {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let left_overhang = RectI32 {
        x: -40,
        y: 100,
        width: 320,
        height: 240,
    };
    let v1 = compute_box_backdrop_view(BitmapId(1), 480, 270, mon, left_overhang, 1.0);
    let r1 = v1.src.expect("src");
    assert!((r1.x - 0.0).abs() < 0.01);
    assert!((r1.width - 70.0).abs() < 0.01);

    let right_overhang = RectI32 {
        x: 1720,
        y: 100,
        width: 320,
        height: 240,
    };
    let v2 = compute_box_backdrop_view(BitmapId(1), 480, 270, mon, right_overhang, 1.0);
    let r2 = v2.src.expect("src");
    assert!((r2.x - 430.0).abs() < 0.01);
    assert!((r2.width - 50.0).abs() < 0.01);
}
