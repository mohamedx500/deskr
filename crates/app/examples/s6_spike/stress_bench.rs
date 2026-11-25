//! 100 open/close cycles and 1,000-item viewport stress benchmarks for `s6_spike`.

use std::io::Write;
use std::time::{Duration, Instant};

use deskr_core::ItemId;
use deskr_features::icon_cache::{IconCache, IconCacheConfig, IconCacheKey};
use deskr_platform::{
    DecodedBitmap, DesktopHost, IconProvider, IconRequest, IconRequestKind, IconSourceKey,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_window::pump_pending_messages;
use deskr_platform_windows::desktop_window_state::count_deskr_windows_on_current_desktop;
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_platform_windows::ole_drag_drop::OleStaGuard;
use deskr_platform_windows::process_metrics::sample_current_process_metrics;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::anim::{SpringParams, SpringState};
use deskr_ui_kit::{
    BitmapId, FrameScene, LayoutDirection, NativeSurfaceHandle, RendererBackend, SurfaceConfig,
};

use crate::report::{Box1000Report, Cycles100Report, bytes_to_mb, bytes_to_mib, summarize_ms};
use crate::scene_helper::{
    BOX_H, BOX_W, S6Corpus, build_box_scene, create_box_window, create_s6_corpus, init_d2d_surfaces,
};

const CYCLES_COUNT: u32 = 100;
pub(crate) const BOX_1000_ITEMS: usize = 1000;
pub(crate) const VIEWPORT_FRAMES: usize = 144;

pub(crate) struct LogicalItem {
    pub(crate) _id: ItemId,
    pub(crate) corpus_idx: usize,
    pub(crate) key: IconCacheKey,
}

pub(crate) fn run_cycles_100() -> Result<(), String> {
    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let hierarchy = WindowsDesktopHost
        .detect_desktop_hierarchy()
        .map_err(|e| e.to_string())?;
    let baseline_windows = count_deskr_windows_on_current_desktop();
    let mut renderer = D2dRenderer::new().map_err(|e| e.to_string())?;
    let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Ltr, 32);
    let mut cycle_ms = Vec::with_capacity(CYCLES_COUNT as usize);
    let mut pws_after_10 = 0u64;
    let mut pws_after_100 = 0u64;

    for idx in 0..CYCLES_COUNT {
        cycle_ms.push(run_single_cycle(
            hierarchy.desktop_root_hwnd,
            &mut renderer,
            &mut scene,
        )?);
        if idx == 9 {
            pws_after_10 = sample_current_process_metrics()
                .map_err(|e| e.to_string())?
                .private_working_set_bytes;
        } else if idx + 1 == CYCLES_COUNT {
            pws_after_100 = sample_current_process_metrics()
                .map_err(|e| e.to_string())?
                .private_working_set_bytes;
        }
    }

    drop(renderer);
    pump_pending_messages();
    let after_windows = count_deskr_windows_on_current_desktop();
    let timing = summarize_ms(&cycle_ms);
    let report = Cycles100Report {
        cycles: CYCLES_COUNT,
        pws_after_10_bytes: pws_after_10,
        pws_after_10_mib: bytes_to_mib(pws_after_10),
        pws_after_100_bytes: pws_after_100,
        pws_after_100_mib: bytes_to_mib(pws_after_100),
        pws_delta_mib: (pws_after_100 as f64 - pws_after_10 as f64) / (1024.0 * 1024.0),
        cycle_mean_ms: timing.mean_ms,
        cycle_p95_ms: timing.p95_ms,
        cycle_max_ms: timing.max_ms,
        leaked_windows: after_windows.saturating_sub(baseline_windows),
    };
    let json = serde_json::to_string(&report).map_err(|e| e.to_string())?;
    println!("S6_CYCLES_CHILD={json}");
    let _ = std::io::stdout().flush();
    Ok(())
}

fn run_single_cycle(
    root_hwnd: isize,
    renderer: &mut D2dRenderer,
    scene: &mut FrameScene,
) -> Result<f64, String> {
    let t0 = Instant::now();
    let win = create_box_window(root_hwnd, 120, 120, "deskr_s6_cycle")?;
    let surf_id = renderer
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
    build_box_scene(scene, 0, &[None; 20], 0.0, 1.0);
    renderer
        .render_frame_deferred(surf_id, scene)
        .map_err(|e| e.to_string())?;
    renderer.commit_batch().map_err(|e| e.to_string())?;
    renderer
        .destroy_surface(surf_id)
        .map_err(|e| e.to_string())?;
    drop(win);
    pump_pending_messages();
    Ok(t0.elapsed().as_secs_f64() * 1000.0)
}

pub(crate) fn run_box_1000() -> Result<(), String> {
    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let _ole = OleStaGuard::init().map_err(|e| e.to_string())?;
    let corpus = create_s6_corpus()?;
    let bitmaps = extract_corpus_bitmaps(&corpus)?;
    let items = build_logical_items();

    let hierarchy = WindowsDesktopHost
        .detect_desktop_hierarchy()
        .map_err(|e| e.to_string())?;
    let win = create_box_window(hierarchy.desktop_root_hwnd, 140, 140, "deskr_s6_box1000")?;
    let (mut renderer, surf_ids) = init_d2d_surfaces(std::slice::from_ref(&win))?;
    let mut cache = IconCache::new(IconCacheConfig {
        max_bytes: 8 * 1024 * 1024,
        max_entries: 512,
        ..IconCacheConfig::default()
    });
    seed_cache(&mut cache, &items, &bitmaps, &mut renderer, 512)?;

    let (frame_times, min_rendered_tiles, total_blank_tiles) =
        run_1000_scroll_frames(&items, &bitmaps, &mut cache, &mut renderer, surf_ids[0])?;
    let mem = sample_current_process_metrics().map_err(|e| e.to_string())?;
    let timing = summarize_ms(&frame_times);
    let report = Box1000Report {
        item_count: items.len(),
        cache_len: cache.len(),
        cache_bytes: cache.total_bytes(),
        cache_evictions: cache.evictions(),
        min_rendered_tiles,
        total_blank_tiles,
        frame_mean_ms: timing.mean_ms,
        frame_p95_ms: timing.p95_ms,
        frame_max_ms: timing.max_ms,
        pws_bytes: mem.private_working_set_bytes,
        pws_mb: bytes_to_mb(mem.private_working_set_bytes),
        pws_mib: bytes_to_mib(mem.private_working_set_bytes),
    };

    cache.clear(&mut renderer);
    drop(renderer);
    drop(win);
    drop(corpus);
    pump_pending_messages();

    let json = serde_json::to_string(&report).map_err(|e| e.to_string())?;
    println!("S6_BOX1000_CHILD={json}");
    let _ = std::io::stdout().flush();
    Ok(())
}

fn extract_corpus_bitmaps(corpus: &S6Corpus) -> Result<Vec<DecodedBitmap>, String> {
    let provider = WindowsIconProvider;
    let mut out = Vec::with_capacity(corpus.items.len());
    for path in &corpus.items {
        let bmp = provider
            .extract_icon(&IconRequest {
                path: path.clone(),
                source_hint: None,
                target_px: 48,
                kind: IconRequestKind::IconOrThumbnail,
                crop_square: false,
            })
            .map_err(|e| e.to_string())?;
        out.push(bmp);
    }
    Ok(out)
}

pub(crate) fn build_logical_items() -> Vec<LogicalItem> {
    (0..BOX_1000_ITEMS)
        .map(|i| LogicalItem {
            _id: ItemId(i as u64),
            corpus_idx: i % 60,
            key: IconCacheKey {
                source: IconSourceKey::Path(format!("box1000_item_{i}")),
                target_px: 48,
                kind: IconRequestKind::IconOrThumbnail,
            },
        })
        .collect()
}

pub(crate) fn seed_cache(
    cache: &mut IconCache,
    items: &[LogicalItem],
    bitmaps: &[DecodedBitmap],
    renderer: &mut impl RendererBackend,
    count: usize,
) -> Result<(), String> {
    for item in items.iter().take(count) {
        let bmp = bitmaps[item.corpus_idx % bitmaps.len()].clone();
        cache
            .insert(item.key.clone(), bmp, None, renderer)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn box_1000_scroll_offset(frame: usize) -> usize {
    (492 + frame).min(BOX_1000_ITEMS - 20)
}

fn run_1000_scroll_frames(
    items: &[LogicalItem],
    bitmaps: &[DecodedBitmap],
    cache: &mut IconCache,
    renderer: &mut D2dRenderer,
    surf_id: u64,
) -> Result<(Vec<f64>, usize, usize), String> {
    let mut times = Vec::with_capacity(VIEWPORT_FRAMES);
    let mut spring = SpringState::settled(0.0);
    let params = SpringParams::default();
    let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Rtl, 48);
    let mut tiles: [Option<BitmapId>; 20] = [None; 20];
    let mut min_rendered_tiles = 20usize;
    let mut total_blank_tiles = 0usize;

    for frame in 0..VIEWPORT_FRAMES {
        let t0 = Instant::now();
        step_viewport_spring(&mut spring, params, frame);
        let offset = box_1000_scroll_offset(frame);
        populate_viewport_tiles_budgeted(
            &items[offset..offset + 20],
            bitmaps,
            cache,
            renderer,
            &mut tiles,
            t0,
        )?;
        let present = tiles.iter().filter(|t| t.is_some()).count();
        min_rendered_tiles = min_rendered_tiles.min(present);
        total_blank_tiles += 20usize.saturating_sub(present);
        build_box_scene(&mut scene, 1, &tiles, spring.value * 0.25, 1.0);
        renderer
            .render_frame_deferred(surf_id, &scene)
            .map_err(|e| e.to_string())?;
        renderer.commit_batch().map_err(|e| e.to_string())?;
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        pump_pending_messages();
        if let Some(rem) = Duration::from_micros(6_944).checked_sub(t0.elapsed()) {
            std::thread::sleep(rem);
        }
    }
    Ok((times, min_rendered_tiles, total_blank_tiles))
}

pub(crate) fn populate_viewport_tiles_budgeted(
    slice: &[LogicalItem],
    bitmaps: &[DecodedBitmap],
    cache: &mut IconCache,
    renderer: &mut impl RendererBackend,
    tiles: &mut [Option<BitmapId>; 20],
    frame_start: Instant,
) -> Result<(), String> {
    let mut uploads = 0usize;
    for (slot, item) in slice.iter().enumerate() {
        let id = match cache.get_bitmap(&item.key, renderer) {
            Ok(Some(existing)) => Some(existing),
            Ok(None)
                if uploads == 0
                    || (uploads < 2 && frame_start.elapsed() < Duration::from_micros(450)) =>
            {
                uploads += 1;
                Some(
                    cache
                        .insert(
                            item.key.clone(),
                            bitmaps[item.corpus_idx % bitmaps.len()].clone(),
                            None,
                            renderer,
                        )
                        .map_err(|e| e.to_string())?,
                )
            }
            Ok(None) => None,
            Err(err) => return Err(err.to_string()),
        };
        tiles[slot] = id;
    }
    Ok(())
}

pub(crate) fn step_viewport_spring(spring: &mut SpringState, params: SpringParams, frame: usize) {
    if frame.is_multiple_of(36) {
        spring.target = if (frame / 36).is_multiple_of(2) {
            10.0
        } else {
            0.0
        };
    }
    spring.step(params, 1.0 / 144.0);
}

pub(crate) fn populate_viewport_tiles(
    slice: &[LogicalItem],
    bitmaps: &[DecodedBitmap],
    cache: &mut IconCache,
    renderer: &mut impl RendererBackend,
    tiles: &mut [Option<BitmapId>; 20],
) -> Result<(), String> {
    for (slot, item) in slice.iter().enumerate() {
        let id = match cache.get_bitmap(&item.key, renderer) {
            Ok(Some(existing)) => existing,
            Ok(None) => cache
                .insert(
                    item.key.clone(),
                    bitmaps[item.corpus_idx % bitmaps.len()].clone(),
                    None,
                    renderer,
                )
                .map_err(|e| e.to_string())?,
            Err(err) => return Err(err.to_string()),
        };
        tiles[slot] = Some(id);
    }
    Ok(())
}
