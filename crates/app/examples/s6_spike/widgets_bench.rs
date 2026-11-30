//! 3-box + 4-core-widget single-process Direct2D + steady-state PWS (`<= 50 MB`) probe (`M3`).

use std::io::Write;
use std::time::{Duration, Instant};

use deskr_core::{LocalWallTime, WidgetsConfig};
use deskr_platform::{DesktopHost, SurfacePresentationMode};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_surface::capture_window_pixel_rgba;
use deskr_platform_windows::desktop_window::{
    DesktopLayerWindow, DesktopWindowConfig, pump_pending_messages,
};
use deskr_platform_windows::desktop_window_state::wait_idle_pumping_messages;
use deskr_platform_windows::process_io::sample_current_process_io;
use deskr_platform_windows::process_metrics::{
    sample_current_process_cpu_100ns, sample_current_process_metrics,
};
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    Color, DesignTokens, FrameScene, LayoutDirection, NativeSurfaceHandle, RendererBackend,
    SurfaceConfig, WidgetLabels, WidgetSceneInput, build_widget_scene,
};

use crate::report::{Widgets4CoreReport, bytes_to_mb, bytes_to_mib, summarize_ms};
use crate::scene_helper::{build_box_scene, create_three_boxes, init_d2d_surfaces};

const FRAMES_WIDGETS: usize = 144;

pub(crate) fn run_widgets_4core() -> Result<(), String> {
    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let hierarchy = WindowsDesktopHost
        .detect_desktop_hierarchy()
        .map_err(|e| e.to_string())?;

    let box_windows = create_three_boxes(hierarchy.desktop_root_hwnd)?;
    let (mut renderer, box_surfs) = init_d2d_surfaces(&box_windows)?;

    let mut wcfg = WidgetsConfig {
        enabled: true,
        instances: Vec::new(),
    };
    wcfg.ensure_default_four("PRIMARY");
    let (widget_windows, widget_surfs) =
        create_four_widget_surfaces(hierarchy.desktop_root_hwnd, &wcfg, &mut renderer)?;

    render_initial_boxes(&mut renderer, &box_surfs)?;
    let frame_times = run_widget_frames(&mut renderer, &widget_surfs, &wcfg)?;
    let draw_ok = verify_widgets_drawn(&widget_windows)?;

    let report = measure_widgets_idle(&frame_times, wcfg.instances.len(), draw_ok)?;
    let json = serde_json::to_string(&report).map_err(|e| e.to_string())?;
    println!("S6_WIDGETS_CHILD={json}");
    let _ = std::io::stdout().flush();

    drop(renderer);
    drop(widget_windows);
    drop(box_windows);
    pump_pending_messages();
    Ok(())
}

fn create_four_widget_surfaces(
    root_hwnd: isize,
    wcfg: &WidgetsConfig,
    renderer: &mut D2dRenderer,
) -> Result<(Vec<DesktopLayerWindow>, Vec<u64>), String> {
    let mut wins = Vec::with_capacity(wcfg.instances.len());
    let mut surfs = Vec::with_capacity(wcfg.instances.len());
    for (idx, inst) in wcfg.instances.iter().enumerate() {
        let w = inst.placement.rect_dip.width.max(180.0) as i32;
        let h = inst.placement.rect_dip.height.max(120.0) as i32;
        let win = DesktopLayerWindow::create(
            root_hwnd,
            &DesktopWindowConfig {
                title: format!("deskr_s6_widget_{idx}"),
                x: 100 + (idx as i32) * 280,
                y: 480,
                width: w,
                height: h,
                presentation: SurfacePresentationMode::DirectComposition,
                corner_radius_px: 12,
            },
        )
        .map_err(|e| e.to_string())?;
        let sid = renderer
            .create_surface(
                NativeSurfaceHandle(win.raw_hwnd()),
                SurfaceConfig {
                    width: w as u32,
                    height: h as u32,
                    dpi: win.current_dpi().max(96) as f32,
                    premultiplied_alpha: true,
                },
            )
            .map_err(|e| e.to_string())?;
        wins.push(win);
        surfs.push(sid);
    }
    Ok((wins, surfs))
}

fn render_initial_boxes(renderer: &mut D2dRenderer, box_surfs: &[u64]) -> Result<(), String> {
    let empty_tiles = [None; 20];
    for (idx, &sid) in box_surfs.iter().enumerate() {
        let dir = if idx > 0 {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        };
        let mut scene = FrameScene::with_capacity(420.0, 320.0, dir, 48);
        build_box_scene(&mut scene, idx, &empty_tiles, 0.0, 1.0);
        renderer
            .render_frame_deferred(sid, &scene)
            .map_err(|e| e.to_string())?;
    }
    renderer.commit_batch().map_err(|e| e.to_string())
}

fn alloc_widget_scenes(wcfg: &WidgetsConfig) -> Vec<FrameScene> {
    wcfg.instances
        .iter()
        .map(|w| {
            FrameScene::with_capacity(
                w.placement.rect_dip.width,
                w.placement.rect_dip.height,
                LayoutDirection::Ltr,
                48,
            )
        })
        .collect()
}

fn run_widget_frames(
    renderer: &mut D2dRenderer,
    widget_surfs: &[u64],
    wcfg: &WidgetsConfig,
) -> Result<Vec<f64>, String> {
    let labels = WidgetLabels::default();
    let tokens_ltr = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), false);
    let tokens_rtl = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), true);
    let mut scenes = alloc_widget_scenes(wcfg);
    let mut times = Vec::with_capacity(FRAMES_WIDGETS);

    for frame in 0..FRAMES_WIDGETS {
        let t0 = Instant::now();
        let local_time = LocalWallTime {
            hour: 10,
            minute: 42,
            second: (frame % 60) as u8,
        };
        for (idx, (inst, &sid)) in wcfg.instances.iter().zip(widget_surfs.iter()).enumerate() {
            let rtl = idx == 2;
            let dir = if rtl {
                LayoutDirection::Rtl
            } else {
                LayoutDirection::Ltr
            };
            let input = WidgetSceneInput {
                instance: inst,
                width_dip: inst.placement.rect_dip.width,
                height_dip: inst.placement.rect_dip.height,
                dir,
                locale: if rtl { "ar" } else { "en" },
                local_time,
                unix_secs: 1_795_915_800 + frame as u64,
                pomodoro_running: frame % 2 == 0,
                notes_focused: false,
                labels: &labels,
            };
            let tokens = if rtl { &tokens_rtl } else { &tokens_ltr };
            let _ = build_widget_scene(&input, tokens, &mut scenes[idx]);
            renderer
                .render_frame_deferred(sid, &scenes[idx])
                .map_err(|e| e.to_string())?;
        }
        renderer.commit_batch().map_err(|e| e.to_string())?;
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        pump_pending_messages();
        if let Some(rem) = Duration::from_micros(6_944).checked_sub(t0.elapsed()) {
            std::thread::sleep(rem);
        }
    }
    Ok(times)
}

fn verify_widgets_drawn(wins: &[DesktopLayerWindow]) -> Result<bool, String> {
    if wins.len() != 4 {
        return Ok(false);
    }
    for win in wins {
        let rgba = capture_window_pixel_rgba(win.raw_hwnd(), 24, 18).map_err(|e| e.to_string())?;
        if rgba.3 == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

fn measure_widgets_idle(
    frame_times: &[f64],
    widget_count: usize,
    draw_ok: bool,
) -> Result<Widgets4CoreReport, String> {
    let _ = wait_idle_pumping_messages(Duration::from_secs(1));
    pump_pending_messages();

    let t0 = Instant::now();
    let cpu0 = sample_current_process_cpu_100ns().map_err(|e| e.to_string())?;
    let io0 = sample_current_process_io().map_err(|e| e.to_string())?;
    let _ = wait_idle_pumping_messages(Duration::from_secs(5));
    let elapsed = t0.elapsed().as_secs_f64().max(1e-6);
    let cpu1 = sample_current_process_cpu_100ns().map_err(|e| e.to_string())?;
    let io1 = sample_current_process_io().map_err(|e| e.to_string())?;
    let mem = sample_current_process_metrics().map_err(|e| e.to_string())?;

    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get) as f64;
    let idle_cpu_pct =
        ((cpu1.saturating_sub(cpu0) as f64) / (elapsed * 10_000_000.0 * cpus)) * 100.0;
    let timing = summarize_ms(frame_times);

    Ok(Widgets4CoreReport {
        widget_count,
        frame_mean_ms: timing.mean_ms,
        frame_p95_ms: timing.p95_ms,
        frame_max_ms: timing.max_ms,
        pws_bytes: mem.private_working_set_bytes,
        pws_mb: bytes_to_mb(mem.private_working_set_bytes),
        pws_mib: bytes_to_mib(mem.private_working_set_bytes),
        idle_cpu_pct,
        idle_disk_write_ops: io1.write_ops.saturating_sub(io0.write_ops),
        draw_ok,
    })
}
