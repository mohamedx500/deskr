//! Spike S3 Icon/Thumbnail Pipeline, Bounded LRU, DPI Scaling & `DrawBitmap` benchmark.

use std::sync::Arc;
use std::time::{Duration, Instant};

use deskr_features::icon_cache::{
    IconCache, IconCacheConfig, IconCacheKey, IconWorkerPool, quantize_icon_px,
};
use deskr_platform::DesktopHost;
use deskr_platform::{IconProvider, IconRequest, IconRequestKind, IconSourceKey};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_window::{DesktopLayerWindow, pump_pending_messages};
use deskr_platform_windows::desktop_window_state::wait_idle_pumping_messages;
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_platform_windows::ole_drag_drop::OleStaGuard;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{BitmapId, FrameScene, LayoutDirection, RendererBackend};

use crate::box_scene::{
    BOX_H, BOX_W, BoxDirty, create_three_boxes, ensure_boxes_drawn, init_d2d_surfaces,
    render_dirty_boxes, tile_has_non_bg_pixel, tile_rect,
};
use crate::fixture::{S3Corpus, create_s3_corpus};
use crate::metrics::{run_idle_measurement, summarize};

const FRAMES_144HZ: usize = 144;
const FRAME_UPLOAD_BUDGET_US: u64 = 450;

pub fn run_icon_mode() -> Result<(), String> {
    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let _ole = OleStaGuard::init().map_err(|e| e.to_string())?;
    let corpus = create_s3_corpus()?;
    let provider = Arc::new(WindowsIconProvider);

    let (cold_mean, cold_p95, cold_max, premul_ok, thumbs_ok) =
        verify_60_item_extraction(&*provider, &corpus)?;
    let rename_ok = verify_file_id_rename(&*provider, &corpus)?;
    let dpi_ok = verify_dpi_buckets(&*provider, &corpus)?;

    let hierarchy = WindowsDesktopHost
        .detect_desktop_hierarchy()
        .map_err(|e| e.to_string())?;
    let windows = create_three_boxes(hierarchy.desktop_root_hwnd)?;
    let (mut renderer, surf_ids) = init_d2d_surfaces(&windows)?;

    let (evict_ok, warm_mean_us) =
        verify_lru_eviction_and_warm(&*provider, &corpus, &mut renderer)?;
    let (async_mean, async_p95, async_max, draw_bitmap_ok, mut active_cache) =
        run_async_144hz_and_draw_verify(provider, &corpus, &windows, &mut renderer, &surf_ids)?;

    let _ = wait_idle_pumping_messages(Duration::from_millis(2500));
    let (idle_cpu_pct, wakeups, pws_mb, ws_mb, commit_mb) = run_idle_measurement()?;

    active_cache.clear(&mut renderer);
    drop(renderer);
    drop(windows);
    drop(corpus);
    pump_pending_messages();

    println!(
        "S3_ICON_RESULT items={} premul_ok={} thumbs_ok={} rename_ok={} dpi_ok={} evict_ok={} draw_bitmap_ok={} cold_mean_ms={:.3} cold_p95_ms={:.3} cold_max_ms={:.3} warm_mean_us={:.2} async_mean_ms={:.3} async_p95_ms={:.3} async_max_ms={:.3} pws_mb={:.3} ws_mb={:.3} commit_mb={:.3} idle_cpu_pct={:.3} wakeups={}",
        60,
        premul_ok,
        thumbs_ok,
        rename_ok,
        dpi_ok,
        evict_ok,
        draw_bitmap_ok,
        cold_mean,
        cold_p95,
        cold_max,
        warm_mean_us,
        async_mean,
        async_p95,
        async_max,
        pws_mb,
        ws_mb,
        commit_mb,
        idle_cpu_pct,
        wakeups
    );
    Ok(())
}

fn verify_60_item_extraction(
    provider: &dyn IconProvider,
    corpus: &S3Corpus,
) -> Result<(f64, f64, f64, bool, bool), String> {
    let mut times_ms = Vec::with_capacity(corpus.items.len());
    let mut premul_ok = true;
    let mut img_thumbs = 0usize;
    for path in &corpus.items {
        let t0 = Instant::now();
        let bmp = provider
            .extract_icon(&IconRequest {
                path: path.clone(),
                source_hint: None,
                target_px: 48,
                kind: IconRequestKind::IconOrThumbnail,
                crop_square: false,
            })
            .map_err(|e| format!("extract {}: {e}", path.display()))?;
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        let has_alpha = bmp.pixels.as_chunks::<4>().0.iter().any(|px| px[3] > 0);
        if bmp.width == 0 || bmp.height == 0 || !has_alpha || !bmp.is_valid_premultiplied() {
            premul_ok = false;
        }
        if path.extension().and_then(|e| e.to_str()) == Some("png") && bmp.is_thumbnail {
            img_thumbs += 1;
        }
    }
    let (mean, p95, max) = summarize(&times_ms);
    Ok((mean, p95, max, premul_ok, img_thumbs > 0))
}

fn verify_file_id_rename(provider: &dyn IconProvider, corpus: &S3Corpus) -> Result<bool, String> {
    let k1 = provider
        .resolve_source_key(&corpus.rename_target)
        .map_err(|e| e.to_string())?;
    let after = corpus.root.join("rename_after.txt");
    std::fs::rename(&corpus.rename_target, &after).map_err(|e| e.to_string())?;
    let k2 = provider
        .resolve_source_key(&after)
        .map_err(|e| e.to_string())?;
    Ok(matches!(k1, IconSourceKey::FileId { .. }) && k1 == k2)
}

fn verify_dpi_buckets(provider: &dyn IconProvider, corpus: &S3Corpus) -> Result<bool, String> {
    let b96 = quantize_icon_px(32.0, 96.0);
    let b144 = quantize_icon_px(32.0, 144.0);
    let b192 = quantize_icon_px(32.0, 192.0);
    let b48_192 = quantize_icon_px(48.0, 192.0);
    if (b96, b144, b192, b48_192) != (32, 48, 64, 96) {
        return Ok(false);
    }
    for px in [b96, b144, b192, b48_192] {
        let bmp = provider
            .extract_icon(&IconRequest {
                path: corpus.items[0].clone(),
                source_hint: None,
                target_px: px,
                kind: IconRequestKind::IconOnly,
                crop_square: false,
            })
            .map_err(|e| e.to_string())?;
        if bmp.width == 0 || !bmp.is_valid_premultiplied() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn verify_lru_eviction_and_warm(
    provider: &dyn IconProvider,
    corpus: &S3Corpus,
    renderer: &mut D2dRenderer,
) -> Result<(bool, f64), String> {
    let mut cache = IconCache::new(IconCacheConfig {
        max_bytes: 8 * 1024 * 1024,
        max_entries: 64,
        ..IconCacheConfig::default()
    });
    let mut keys = Vec::with_capacity(120);
    for px in [48u32, 64u32] {
        for path in &corpus.items {
            let source = provider
                .resolve_source_key(path)
                .map_err(|e| e.to_string())?;
            let bmp = provider
                .extract_icon(&IconRequest {
                    path: path.clone(),
                    source_hint: Some(source.clone()),
                    target_px: px,
                    kind: IconRequestKind::IconOrThumbnail,
                    crop_square: false,
                })
                .map_err(|e| e.to_string())?;
            let key = IconCacheKey {
                source,
                target_px: px,
                kind: IconRequestKind::IconOrThumbnail,
            };
            cache
                .insert(key.clone(), bmp, None, renderer)
                .map_err(|e| e.to_string())?;
            keys.push(key);
        }
    }
    let bounded = cache.len() <= 64
        && renderer.bitmap_count() <= 64
        && cache.total_bytes() <= 8 * 1024 * 1024
        && cache.evictions() >= 56;

    let t0 = Instant::now();
    let mut warm_hits = 0usize;
    for key in keys.iter().skip(60) {
        if cache
            .get_bitmap(key, renderer)
            .map_err(|e| e.to_string())?
            .is_some()
        {
            warm_hits += 1;
        }
    }
    let warm_mean_us = t0.elapsed().as_secs_f64() * 1_000_000.0 / 60.0;
    cache.clear(renderer);
    Ok((
        bounded && warm_hits == 60 && renderer.bitmap_count() == 0,
        warm_mean_us,
    ))
}

struct AsyncFrameState {
    cache: IconCache,
    keys: Vec<IconCacheKey>,
    tile_bitmaps: Vec<Option<BitmapId>>,
    dirty: [BoxDirty; 3],
    scene: FrameScene,
    completed_count: usize,
}

fn run_async_144hz_and_draw_verify(
    provider: Arc<dyn IconProvider>,
    corpus: &S3Corpus,
    windows: &[DesktopLayerWindow],
    renderer: &mut D2dRenderer,
    surf_ids: &[u64],
) -> Result<(f64, f64, f64, bool, IconCache), String> {
    let pool = IconWorkerPool::new(provider, 2, 128, None);
    let mut state = AsyncFrameState {
        cache: IconCache::default(),
        keys: submit_all_icons(&pool, corpus)?,
        tile_bitmaps: vec![None; 60],
        dirty: [BoxDirty::Full; 3],
        scene: FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Ltr, 32),
        completed_count: 0,
    };
    let mut frame_ms = Vec::with_capacity(FRAMES_144HZ);
    for frame in 0..FRAMES_144HZ {
        frame_ms.push(run_one_144hz_frame(
            frame, &pool, renderer, surf_ids, &mut state,
        )?);
    }
    drain_remaining_icons(&pool, renderer, &mut state, Duration::from_secs(10))?;
    pool.shutdown();

    ensure_boxes_drawn(
        renderer,
        surf_ids,
        &mut state.cache,
        &state.keys,
        corpus,
        &mut state.tile_bitmaps,
        &mut state.dirty,
        &mut state.scene,
    )?;
    assert!(
        state.tile_bitmaps.iter().all(Option::is_some),
        "all 60 tile_bitmaps must be uploaded"
    );
    let mut draw_ok = true;
    for win in windows {
        draw_ok &= tile_has_non_bg_pixel(win.raw_hwnd())?;
    }
    pump_pending_messages();
    let (mean, p95, max) = summarize(&frame_ms);
    Ok((mean, p95, max, draw_ok, state.cache))
}

fn run_one_144hz_frame(
    frame: usize,
    pool: &IconWorkerPool,
    renderer: &mut D2dRenderer,
    surf_ids: &[u64],
    state: &mut AsyncFrameState,
) -> Result<f64, String> {
    let t0 = Instant::now();
    if frame > 0 {
        for idx in 0..2 {
            if idx > 0 && t0.elapsed() >= Duration::from_micros(FRAME_UPLOAD_BUDGET_US) {
                break;
            }
            let Some(done) = pool.drain_completed(1).into_iter().next() else {
                break;
            };
            upload_completed_icon(done, renderer, state)?;
        }
    }
    let pulse = ((frame as f32 * 0.08).sin() * 0.5 + 0.5) * 0.1 + 0.9;
    if state.tile_bitmaps[0].is_some() {
        state.dirty[0].mark_rect(tile_rect(0));
    }
    render_dirty_boxes(
        renderer,
        surf_ids,
        &mut state.scene,
        &state.tile_bitmaps,
        &mut state.dirty,
        pulse,
    )?;
    renderer.commit_batch().map_err(|e| e.to_string())?;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    pump_pending_messages();
    if let Some(rem) = Duration::from_micros(6_944).checked_sub(t0.elapsed()) {
        std::thread::sleep(rem);
    }
    Ok(elapsed_ms)
}

fn drain_remaining_icons(
    pool: &IconWorkerPool,
    renderer: &mut D2dRenderer,
    state: &mut AsyncFrameState,
    timeout: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    while state.completed_count < state.keys.len() {
        let batch = pool.drain_completed(state.keys.len());
        if batch.is_empty() {
            if Instant::now() >= deadline {
                return Err(format!(
                    "timed out waiting for icon workers: {}/{} completed (in_flight={})",
                    state.completed_count,
                    state.keys.len(),
                    pool.in_flight_count()
                ));
            }
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        for done in batch {
            upload_completed_icon(done, renderer, state)?;
        }
    }
    Ok(())
}

fn upload_completed_icon(
    done: deskr_features::icon_cache::CompletedIcon,
    renderer: &mut D2dRenderer,
    state: &mut AsyncFrameState,
) -> Result<(), String> {
    let bmp = done
        .result
        .map_err(|e| format!("worker icon extraction failed for {:?}: {e}", done.key))?;
    let id = state
        .cache
        .insert(done.key.clone(), bmp, done.content_stamp, renderer)
        .map_err(|e| format!("icon cache insert failed: {e}"))?;
    let pos = state
        .keys
        .iter()
        .position(|k| k == &done.key)
        .ok_or_else(|| format!("unknown completed icon key {:?}", done.key))?;
    state.tile_bitmaps[pos] = Some(id);
    state.dirty[pos / 20].mark_rect(tile_rect(pos % 20));
    state.completed_count += 1;
    Ok(())
}

fn submit_all_icons(pool: &IconWorkerPool, corpus: &S3Corpus) -> Result<Vec<IconCacheKey>, String> {
    let mut keys = Vec::with_capacity(corpus.items.len());
    for (idx, path) in corpus.items.iter().enumerate() {
        let key = IconCacheKey {
            source: IconSourceKey::Path(format!("item_{idx}_{}", path.display())),
            target_px: 48,
            kind: IconRequestKind::IconOrThumbnail,
        };
        let submitted = pool.submit(
            key.clone(),
            IconRequest {
                path: path.clone(),
                source_hint: None,
                target_px: 48,
                kind: IconRequestKind::IconOrThumbnail,
                crop_square: false,
            },
            None,
        );
        if !submitted {
            return Err(format!(
                "failed to submit icon job {idx} ({})",
                path.display()
            ));
        }
        keys.push(key);
    }
    Ok(keys)
}

#[cfg(test)]
#[path = "icon_bench_tests.rs"]
mod tests;
