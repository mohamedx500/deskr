//! Headless CI micro-benchmark and WARP D2D/DComp smoke check for `s6_spike`.

use std::time::Instant;

use deskr_features::icon_cache::{IconCache, IconCacheConfig};
use deskr_platform::DecodedBitmap;
use deskr_platform_windows::desktop_window::pump_pending_messages;
use deskr_platform_windows::process_metrics::sample_current_process_metrics;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::anim::{SpringParams, SpringState};
use deskr_ui_kit::{
    BitmapId, FrameScene, LayoutDirection, NativeSurfaceHandle, NoopRenderer, RendererBackend,
    SurfaceConfig,
};

use crate::report::{CiMicroReport, bytes_to_mb, bytes_to_mib, summarize_ms};
use crate::scene_helper::{BOX_H, BOX_W, build_box_scene, create_box_window};
use crate::stress_bench::{
    BOX_1000_ITEMS, LogicalItem, VIEWPORT_FRAMES, build_logical_items, populate_viewport_tiles,
    seed_cache, step_viewport_spring,
};

pub(crate) fn run_ci_micro() -> Result<CiMicroReport, String> {
    let items = build_logical_items();
    let bitmaps = vec![make_solid_decoded_bitmap(48)];
    let mut noop = NoopRenderer::default();
    let surf_id = noop
        .create_surface(
            NativeSurfaceHandle(1),
            SurfaceConfig {
                width: BOX_W as u32,
                height: BOX_H as u32,
                dpi: 96.0,
                premultiplied_alpha: true,
            },
        )
        .map_err(|e| e.to_string())?;
    let mut cache = IconCache::new(IconCacheConfig {
        max_bytes: 8 * 1024 * 1024,
        max_entries: 512,
        ..IconCacheConfig::default()
    });
    seed_cache(&mut cache, &items, &bitmaps, &mut noop, 540)?;

    let frame_times = run_ci_scroll_frames(&items, &bitmaps, &mut cache, &mut noop, surf_id)?;
    let warp_smoke_ok = run_warp_smoke_check()?;
    let mem = sample_current_process_metrics().map_err(|e| e.to_string())?;
    let timing = summarize_ms(&frame_times);
    let cache_len = cache.len();
    let cache_bytes = cache.total_bytes();
    let cache_evictions = cache.evictions();
    cache.clear(&mut noop);

    Ok(CiMicroReport {
        item_count: items.len(),
        frames: VIEWPORT_FRAMES,
        anim_frame_mean_ms: timing.mean_ms,
        anim_frame_p95_ms: timing.p95_ms,
        anim_frame_max_ms: timing.max_ms,
        cache_len,
        cache_bytes,
        cache_evictions,
        warp_smoke_ok,
        pws_bytes: mem.private_working_set_bytes,
        pws_mb: bytes_to_mb(mem.private_working_set_bytes),
        pws_mib: bytes_to_mib(mem.private_working_set_bytes),
    })
}

fn run_ci_scroll_frames(
    items: &[LogicalItem],
    bitmaps: &[DecodedBitmap],
    cache: &mut IconCache,
    renderer: &mut NoopRenderer,
    surf_id: u64,
) -> Result<Vec<f64>, String> {
    let mut times = Vec::with_capacity(VIEWPORT_FRAMES);
    let mut spring = SpringState::settled(0.0);
    let params = SpringParams::default();
    let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Rtl, 48);
    let mut tiles: [Option<BitmapId>; 20] = [None; 20];

    for frame in 0..VIEWPORT_FRAMES {
        let t0 = Instant::now();
        step_viewport_spring(&mut spring, params, frame);
        let offset = (frame * 6) % (BOX_1000_ITEMS - 20);
        populate_viewport_tiles(
            &items[offset..offset + 20],
            bitmaps,
            cache,
            renderer,
            &mut tiles,
        )?;
        build_box_scene(&mut scene, 1, &tiles, spring.value * 0.25, 1.0);
        renderer
            .render_frame(surf_id, &scene)
            .map_err(|e| e.to_string())?;
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    Ok(times)
}

fn run_warp_smoke_check() -> Result<bool, String> {
    let win = create_box_window(0, 16, 16, "deskr_s6_warp_smoke")?;
    let mut renderer = D2dRenderer::new_warp().map_err(|e| e.to_string())?;
    let surf_id = renderer
        .create_surface(
            NativeSurfaceHandle(win.raw_hwnd()),
            SurfaceConfig {
                width: BOX_W as u32,
                height: BOX_H as u32,
                dpi: 96.0,
                premultiplied_alpha: true,
            },
        )
        .map_err(|e| e.to_string())?;
    let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Rtl, 32);
    build_box_scene(&mut scene, 1, &[None; 20], 0.0, 1.0);
    renderer
        .render_frame_deferred(surf_id, &scene)
        .map_err(|e| e.to_string())?;
    renderer.commit_batch().map_err(|e| e.to_string())?;
    renderer
        .destroy_surface(surf_id)
        .map_err(|e| e.to_string())?;
    drop(renderer);
    drop(win);
    pump_pending_messages();
    Ok(true)
}

fn make_solid_decoded_bitmap(px: u32) -> DecodedBitmap {
    let pixels = vec![0xFF_E0_70_20u32.to_le_bytes(); (px * px) as usize]
        .into_iter()
        .flatten()
        .collect();
    DecodedBitmap {
        width: px,
        height: px,
        pixels,
        is_thumbnail: false,
    }
}
