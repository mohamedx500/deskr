//! Spike S3 Icon/Thumbnail Pipeline, Bounded LRU, DPI Scaling & `DrawBitmap` benchmark.

use std::sync::Arc;
use std::time::{Duration, Instant};

use deskr_features::icon_cache::{
    IconCache, IconCacheConfig, IconCacheKey, IconWorkerPool, quantize_icon_px,
};
use deskr_platform::{
    DesktopHost, IconProvider, IconRequest, IconRequestKind, IconSourceKey, SurfacePresentationMode,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_surface::capture_window_pixel_rgba;
use deskr_platform_windows::desktop_window::{
    DesktopLayerWindow, DesktopWindowConfig, pump_pending_messages,
};
use deskr_platform_windows::desktop_window_state::wait_idle_pumping_messages;
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_platform_windows::ole_drag_drop::OleStaGuard;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    BitmapId, Color, DrawOp, FrameScene, LayoutDirection, NativeSurfaceHandle, Rect,
    RendererBackend, SurfaceConfig,
};

use crate::fixture::{S3Corpus, create_s3_corpus};
use crate::metrics::{run_idle_measurement, summarize};

const BOX_W: f32 = 420.0;
const BOX_H: f32 = 320.0;
const FRAMES_144HZ: usize = 144;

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

fn run_async_144hz_and_draw_verify(
    provider: Arc<dyn IconProvider>,
    corpus: &S3Corpus,
    windows: &[DesktopLayerWindow],
    renderer: &mut D2dRenderer,
    surf_ids: &[u64],
) -> Result<(f64, f64, f64, bool, IconCache), String> {
    let pool = IconWorkerPool::new(provider, 2, 128, None);
    let mut cache = IconCache::default();
    let keys = submit_all_icons(&pool, corpus);
    let mut frame_ms = Vec::with_capacity(FRAMES_144HZ);
    let mut tile_bitmaps: Vec<Option<BitmapId>> = vec![None; 60];
    let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Ltr, 32);

    for frame in 0..FRAMES_144HZ {
        let t0 = Instant::now();
        for done in pool.drain_completed(2) {
            if let Ok(bmp) = done.result
                && let Ok(id) = cache.insert(done.key.clone(), bmp, done.content_stamp, renderer)
                && let Some(pos) = keys.iter().position(|k| k == &done.key)
            {
                tile_bitmaps[pos] = Some(id);
            }
        }
        let pulse = ((frame as f32 * 0.08).sin() * 0.5 + 0.5) * 0.1 + 0.9;
        for (box_idx, &surf_id) in surf_ids.iter().enumerate() {
            build_box_bitmap_scene(
                &mut scene,
                &tile_bitmaps[box_idx * 20..(box_idx + 1) * 20],
                pulse,
            );
            renderer
                .render_frame_deferred(surf_id, &scene)
                .map_err(|e| e.to_string())?;
        }
        renderer.commit_batch().map_err(|e| e.to_string())?;
        frame_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        pump_pending_messages();
        if let Some(rem) = Duration::from_micros(6_944).checked_sub(t0.elapsed()) {
            std::thread::sleep(rem);
        }
    }
    pool.shutdown();

    let bmp0 = ensure_tile0_drawn(
        renderer,
        surf_ids[0],
        &mut cache,
        &keys[0],
        &corpus.items[0],
    )?;
    let draw_ok = bmp0 && tile_has_non_bg_pixel(windows[0].raw_hwnd())?;
    pump_pending_messages();
    let (mean, p95, max) = summarize(&frame_ms);
    Ok((mean, p95, max, draw_ok, cache))
}

fn submit_all_icons(pool: &IconWorkerPool, corpus: &S3Corpus) -> Vec<IconCacheKey> {
    let mut keys = Vec::with_capacity(corpus.items.len());
    for (idx, path) in corpus.items.iter().enumerate() {
        let key = IconCacheKey {
            source: IconSourceKey::Path(format!("item_{idx}_{}", path.display())),
            target_px: 48,
            kind: IconRequestKind::IconOrThumbnail,
        };
        let _ = pool.submit(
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
        keys.push(key);
    }
    keys
}

fn tile_has_non_bg_pixel(hwnd: isize) -> Result<bool, String> {
    for y in [58, 66, 74, 82, 90] {
        for x in [28, 36, 44, 52, 60] {
            let px = capture_window_pixel_rgba(hwnd, x, y).map_err(|e| e.to_string())?;
            if (px.0 != 20 || px.1 != 24 || px.2 != 30) && px.3 > 0 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn ensure_tile0_drawn(
    renderer: &mut D2dRenderer,
    surf_id: u64,
    cache: &mut IconCache,
    key0: &IconCacheKey,
    path0: &std::path::Path,
) -> Result<bool, String> {
    let id = if let Some(id) = cache
        .get_bitmap(key0, renderer)
        .map_err(|e| e.to_string())?
    {
        id
    } else {
        let bmp = WindowsIconProvider
            .extract_icon(&IconRequest {
                path: path0.to_path_buf(),
                source_hint: None,
                target_px: 48,
                kind: IconRequestKind::IconOrThumbnail,
                crop_square: false,
            })
            .map_err(|e| e.to_string())?;
        cache
            .insert(key0.clone(), bmp, None, renderer)
            .map_err(|e| e.to_string())?
    };
    let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Ltr, 4);
    build_box_bitmap_scene(&mut scene, &[Some(id)], 1.0);
    renderer
        .render_frame(surf_id, &scene)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

fn build_box_bitmap_scene(scene: &mut FrameScene, tiles: &[Option<BitmapId>], opacity: f32) {
    scene.clear_preserving_capacity(BOX_W, BOX_H, LayoutDirection::Ltr);
    scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, BOX_W, BOX_H),
        radius: 12.0,
        color: Color::rgba(20, 24, 30, 220),
    });
    for (idx, maybe_id) in tiles.iter().enumerate() {
        if let Some(bitmap) = maybe_id {
            let col = (idx % 4) as f32;
            let row = (idx / 4) as f32;
            scene.push(DrawOp::DrawBitmap {
                bitmap: *bitmap,
                dest: Rect::new(20.0 + col * 96.0, 50.0 + row * 52.0, 48.0, 48.0),
                opacity,
            });
        }
    }
}

fn create_three_boxes(root_hwnd: isize) -> Result<Vec<DesktopLayerWindow>, String> {
    let mut out = Vec::with_capacity(3);
    for (idx, x) in [100i32, 540, 980].into_iter().enumerate() {
        let cfg = DesktopWindowConfig {
            title: format!("deskr_s3_box_{idx}"),
            x,
            y: 120,
            width: BOX_W as i32,
            height: BOX_H as i32,
            presentation: SurfacePresentationMode::DirectComposition,
            corner_radius_px: 12,
        };
        out.push(DesktopLayerWindow::create(root_hwnd, &cfg).map_err(|e| e.to_string())?);
    }
    Ok(out)
}

fn init_d2d_surfaces(windows: &[DesktopLayerWindow]) -> Result<(D2dRenderer, Vec<u64>), String> {
    let mut renderer = D2dRenderer::new().map_err(|e| e.to_string())?;
    let mut ids = Vec::with_capacity(windows.len());
    for win in windows {
        let id = renderer
            .create_surface(
                NativeSurfaceHandle(win.raw_hwnd()),
                SurfaceConfig {
                    width: BOX_W as u32,
                    height: BOX_H as u32,
                    dpi: win.current_dpi().max(96) as f32,
                    premultiplied_alpha: true,
                },
            )
            .map_err(|e| e.to_string())?;
        ids.push(id);
    }
    Ok((renderer, ids))
}
