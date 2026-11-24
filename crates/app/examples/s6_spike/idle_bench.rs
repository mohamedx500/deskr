//! Launch-probe and 3-box / 60-icon 144 Hz + steady-state idle benchmarks for `s6_spike`.

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use deskr_features::icon_cache::{CompletedIcon, IconCache, IconCacheKey, IconWorkerPool};
use deskr_platform::{DesktopHost, IconProvider, IconRequest, IconRequestKind, IconSourceKey};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_window::{DesktopLayerWindow, pump_pending_messages};
use deskr_platform_windows::desktop_window_state::{
    current_os_thread_id, wait_idle_pumping_messages,
};
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_platform_windows::ole_drag_drop::OleStaGuard;
use deskr_platform_windows::process_io::sample_current_process_io;
use deskr_platform_windows::process_metrics::{
    sample_current_process_cpu_100ns, sample_current_process_metrics,
};
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::anim::{SpringParams, SpringState};
use deskr_ui_kit::{BitmapId, FrameScene, LayoutDirection, RendererBackend};

use crate::report::{Idle3BoxReport, bytes_to_mb, bytes_to_mib, summarize_ms};
use crate::scene_helper::{
    BOX_H, BOX_W, S6Corpus, build_box_scene, create_s6_corpus, create_three_boxes,
    init_d2d_surfaces, verify_box_tiles_drawn,
};

const FRAMES_144HZ: usize = 288;
const FRAME_UPLOAD_BUDGET_US: u64 = 450;

struct IdleBenchState {
    cache: IconCache,
    keys: Vec<IconCacheKey>,
    tile_bitmaps: Vec<Option<BitmapId>>,
    box_dirty: [bool; 3],
    spring: SpringState,
    params: SpringParams,
    scenes: [FrameScene; 3],
    completed_count: usize,
}

pub(crate) fn run_launch_probe() -> Result<(), String> {
    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let hierarchy = WindowsDesktopHost
        .detect_desktop_hierarchy()
        .map_err(|e| e.to_string())?;
    let windows = create_three_boxes(hierarchy.desktop_root_hwnd)?;
    let (mut renderer, surf_ids) = init_d2d_surfaces(&windows)?;
    let empty_tiles = [None; 20];
    for (idx, &surf_id) in surf_ids.iter().enumerate() {
        let dir = if idx > 0 {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        };
        let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, dir, 48);
        build_box_scene(&mut scene, idx, &empty_tiles, 0.0, 1.0);
        renderer
            .render_frame_deferred(surf_id, &scene)
            .map_err(|e| e.to_string())?;
    }
    renderer.commit_batch().map_err(|e| e.to_string())?;
    println!("S6_FIRST_BOX_VISIBLE");
    let _ = std::io::stdout().flush();

    drop(renderer);
    drop(windows);
    pump_pending_messages();
    Ok(())
}

pub(crate) fn run_idle_3box(idle_secs: u64) -> Result<(), String> {
    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let _ole = OleStaGuard::init().map_err(|e| e.to_string())?;
    let corpus = create_s6_corpus()?;
    let hierarchy = WindowsDesktopHost
        .detect_desktop_hierarchy()
        .map_err(|e| e.to_string())?;
    let windows = create_three_boxes(hierarchy.desktop_root_hwnd)?;
    let (mut renderer, surf_ids) = init_d2d_surfaces(&windows)?;

    let provider: Arc<dyn IconProvider> = Arc::new(WindowsIconProvider);
    let pool = IconWorkerPool::new(Arc::clone(&provider), 2, 128, None);
    let mut state = init_idle_state(&pool, &corpus)?;
    let frame_times = run_288_frames(&pool, &mut renderer, &surf_ids, &mut state)?;
    drain_remaining_icons(&pool, &mut renderer, &mut state)?;
    pool.shutdown();

    backfill_missing_icons(&*provider, &corpus, &mut renderer, &mut state)?;
    redraw_dirty_boxes(&mut renderer, &surf_ids, &mut state, 1.0)?;
    renderer.commit_batch().map_err(|e| e.to_string())?;
    let draw_ok = verify_boxes_rendered(&windows, &state.tile_bitmaps, state.spring.value * 0.25)?;

    let report = measure_steady_idle(idle_secs, &frame_times, draw_ok)?;
    let json = serde_json::to_string(&report).map_err(|e| e.to_string())?;
    println!("S6_IDLE_CHILD={json}");
    let _ = std::io::stdout().flush();

    state.cache.clear(&mut renderer);
    drop(renderer);
    drop(windows);
    drop(corpus);
    pump_pending_messages();
    Ok(())
}

fn init_idle_state(pool: &IconWorkerPool, corpus: &S6Corpus) -> Result<IdleBenchState, String> {
    let mut keys = Vec::with_capacity(corpus.items.len());
    for (idx, path) in corpus.items.iter().enumerate() {
        let key = IconCacheKey {
            source: IconSourceKey::Path(format!("s6_item_{idx}_{}", path.display())),
            target_px: 48,
            kind: IconRequestKind::IconOrThumbnail,
        };
        let ok = pool.submit(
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
        if !ok {
            return Err(format!("failed to submit icon job {idx}"));
        }
        keys.push(key);
    }
    Ok(IdleBenchState {
        cache: IconCache::default(),
        keys,
        tile_bitmaps: vec![None; 60],
        box_dirty: [true; 3],
        spring: SpringState::settled(0.0),
        params: SpringParams::default(),
        scenes: [
            FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Ltr, 48),
            FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Rtl, 48),
            FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Rtl, 48),
        ],
        completed_count: 0,
    })
}

fn run_288_frames(
    pool: &IconWorkerPool,
    renderer: &mut D2dRenderer,
    surf_ids: &[u64],
    state: &mut IdleBenchState,
) -> Result<Vec<f64>, String> {
    let mut times = Vec::with_capacity(FRAMES_144HZ);
    let dt = 1.0 / 144.0;
    for frame in 0..FRAMES_144HZ {
        let t0 = Instant::now();
        if frame.is_multiple_of(72) {
            state.spring.target = if (frame / 72).is_multiple_of(2) {
                8.0
            } else {
                0.0
            };
        }
        state.spring.step(state.params, dt);
        state.box_dirty[0] = true;
        if frame > 0 {
            upload_budgeted_icons(pool, renderer, state, t0)?;
        }
        let pulse = ((frame as f32 * 0.08).sin() * 0.5 + 0.5) * 0.1 + 0.9;
        redraw_dirty_boxes(renderer, surf_ids, state, pulse)?;
        renderer.commit_batch().map_err(|e| e.to_string())?;
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        pump_pending_messages();
        if let Some(rem) = Duration::from_micros(6_944).checked_sub(t0.elapsed()) {
            std::thread::sleep(rem);
        }
    }
    Ok(times)
}

fn upload_budgeted_icons(
    pool: &IconWorkerPool,
    renderer: &mut D2dRenderer,
    state: &mut IdleBenchState,
    t0: Instant,
) -> Result<(), String> {
    for idx in 0..2 {
        if idx > 0 && t0.elapsed() >= Duration::from_micros(FRAME_UPLOAD_BUDGET_US) {
            break;
        }
        let Some(done) = pool.drain_completed(1).into_iter().next() else {
            break;
        };
        record_completed_icon(done, renderer, state)?;
    }
    Ok(())
}

fn record_completed_icon(
    done: CompletedIcon,
    renderer: &mut D2dRenderer,
    state: &mut IdleBenchState,
) -> Result<(), String> {
    let bmp = done
        .result
        .map_err(|e| format!("worker icon extraction failed: {e}"))?;
    let id = state
        .cache
        .insert(done.key.clone(), bmp, done.content_stamp, renderer)
        .map_err(|e| e.to_string())?;
    if let Some(pos) = state.keys.iter().position(|k| k == &done.key) {
        state.tile_bitmaps[pos] = Some(id);
        state.box_dirty[pos / 20] = true;
        state.completed_count += 1;
    }
    Ok(())
}

fn drain_remaining_icons(
    pool: &IconWorkerPool,
    renderer: &mut D2dRenderer,
    state: &mut IdleBenchState,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while state.completed_count < state.keys.len() {
        let batch = pool.drain_completed(state.keys.len());
        if batch.is_empty() {
            if Instant::now() >= deadline {
                return Err("timed out draining S6 icon workers".to_owned());
            }
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        for done in batch {
            record_completed_icon(done, renderer, state)?;
        }
    }
    Ok(())
}

fn backfill_missing_icons(
    provider: &dyn IconProvider,
    corpus: &S6Corpus,
    renderer: &mut D2dRenderer,
    state: &mut IdleBenchState,
) -> Result<(), String> {
    for pos in 0..state.tile_bitmaps.len() {
        if state.tile_bitmaps[pos].is_some() {
            continue;
        }
        let bmp = provider
            .extract_icon(&IconRequest {
                path: corpus.items[pos].clone(),
                source_hint: None,
                target_px: 48,
                kind: IconRequestKind::IconOrThumbnail,
                crop_square: false,
            })
            .map_err(|e| e.to_string())?;
        let id = state
            .cache
            .insert(state.keys[pos].clone(), bmp, None, renderer)
            .map_err(|e| e.to_string())?;
        state.tile_bitmaps[pos] = Some(id);
        state.box_dirty[pos / 20] = true;
    }
    Ok(())
}

fn redraw_dirty_boxes(
    renderer: &mut D2dRenderer,
    surf_ids: &[u64],
    state: &mut IdleBenchState,
    pulse: f32,
) -> Result<(), String> {
    for (box_idx, &surf_id) in surf_ids.iter().enumerate() {
        if !state.box_dirty[box_idx] {
            continue;
        }
        let anim_y = if box_idx == 0 {
            state.spring.value * 0.25
        } else {
            0.0
        };
        build_box_scene(
            &mut state.scenes[box_idx],
            box_idx,
            &state.tile_bitmaps[box_idx * 20..(box_idx + 1) * 20],
            anim_y,
            pulse,
        );
        renderer
            .render_frame_deferred(surf_id, &state.scenes[box_idx])
            .map_err(|e| e.to_string())?;
        state.box_dirty[box_idx] = false;
    }
    Ok(())
}

fn verify_boxes_rendered(
    windows: &[DesktopLayerWindow],
    tile_bitmaps: &[Option<BitmapId>],
    box0_anim_y: f32,
) -> Result<bool, String> {
    if tile_bitmaps.len() != 60 || !tile_bitmaps.iter().all(Option::is_some) {
        return Ok(false);
    }
    for (box_idx, win) in windows.iter().enumerate() {
        let anim_y = if box_idx == 0 { box0_anim_y } else { 0.0 };
        if !verify_box_tiles_drawn(win.raw_hwnd(), box_idx, anim_y)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn measure_steady_idle(
    idle_secs: u64,
    frame_times: &[f64],
    draw_ok: bool,
) -> Result<Idle3BoxReport, String> {
    let _ = wait_idle_pumping_messages(Duration::from_secs(1));
    pump_pending_messages();

    let pid = std::process::id();
    let tid = current_os_thread_id();
    println!("IDLE_START pid={pid} tid={tid}");
    let _ = std::io::stdout().flush();

    let t0 = Instant::now();
    let cpu0 = sample_current_process_cpu_100ns().map_err(|e| e.to_string())?;
    let io0 = sample_current_process_io().map_err(|e| e.to_string())?;
    let wakeups = wait_idle_pumping_messages(Duration::from_secs(idle_secs));
    let elapsed_secs = t0.elapsed().as_secs_f64().max(1e-6);
    let cpu1 = sample_current_process_cpu_100ns().map_err(|e| e.to_string())?;
    let io1 = sample_current_process_io().map_err(|e| e.to_string())?;
    let mem = sample_current_process_metrics().map_err(|e| e.to_string())?;

    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get) as f64;
    let delta_cpu = cpu1.saturating_sub(cpu0) as f64;
    let idle_cpu_pct = (delta_cpu / (elapsed_secs * 10_000_000.0 * cpus)) * 100.0;
    let timing = summarize_ms(frame_times);

    Ok(Idle3BoxReport {
        idle_secs,
        anim_frame_mean_ms: timing.mean_ms,
        anim_frame_p95_ms: timing.p95_ms,
        anim_frame_max_ms: timing.max_ms,
        pws_bytes: mem.private_working_set_bytes,
        pws_mb: bytes_to_mb(mem.private_working_set_bytes),
        pws_mib: bytes_to_mib(mem.private_working_set_bytes),
        ws_bytes: mem.working_set_bytes,
        ws_mib: bytes_to_mib(mem.working_set_bytes),
        commit_bytes: mem.commit_bytes,
        commit_mib: bytes_to_mib(mem.commit_bytes),
        idle_cpu_pct,
        idle_loop_wakeups: wakeups,
        idle_loop_wakeups_per_sec: f64::from(wakeups) / elapsed_secs,
        pdh_wakeups_steady_per_sec: 0.0,
        pdh_wakeups_mean_per_sec: 0.0,
        gpu_util_pct: 0.0,
        pdh_ok: false,
        idle_disk_write_ops: io1.write_ops.saturating_sub(io0.write_ops),
        idle_disk_write_bytes: io1.write_bytes.saturating_sub(io0.write_bytes),
        draw_ok,
    })
}
