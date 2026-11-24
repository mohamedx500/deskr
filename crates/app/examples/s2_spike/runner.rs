//! Isolated child benchmark execution on `WinSta0\Default` for Baseline and Option A (`D2D`).

use std::io::Write;
use std::time::{Duration, Instant};

use deskr_platform::{DesktopHost, PlatformError, SurfacePresentationMode};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_surface::{capture_window_pixel_rgba, toggle_desktop_win_d};
use deskr_platform_windows::desktop_window::{
    DesktopLayerWindow, DesktopWindowConfig, pump_pending_messages,
};
use deskr_platform_windows::desktop_window_state::{
    current_os_thread_id, wait_idle_pumping_messages,
};
use deskr_platform_windows::process_metrics::sample_current_process_metrics;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    NativeSurfaceHandle, Rect, RendererBackend, SurfaceConfig, TextDirection, TextMeasurer,
    TextRequest, TextStyle,
};

use crate::scene_fixture::{BOX_H, BOX_W, S2SceneDriver};

const FRAMES_144HZ: usize = 288;
const IDLE_DURATION_SECS: u64 = 2;

#[derive(Debug, Clone)]
pub struct ChildMetrics {
    pub mode: String,
    pub private_ws_mb: f64,
    pub working_set_mb: f64,
    pub commit_mb: f64,
    pub frame_mean_ms: f64,
    pub frame_p95_ms: f64,
    pub frame_max_ms: f64,
    pub idle_cpu_pct: f64,
    pub idle_loop_wakeups: u32,
    pub z_order_valid: bool,
    pub excluded_taskbar_alttab: bool,
    pub not_cloaked: bool,
    pub survived_win_d: bool,
    pub alpha_corners_ok: bool,
    pub rtl_measured_width: f32,
}

pub fn run_child(mode: &str) -> Result<ChildMetrics, String> {
    let is_d2d = mode == "d2d";
    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let hierarchy = WindowsDesktopHost
        .detect_desktop_hierarchy()
        .map_err(|e| e.to_string())?;

    let positions = [(100i32, 120i32), (540, 120), (980, 120)];
    let presentation = if is_d2d {
        SurfacePresentationMode::DirectComposition
    } else {
        SurfacePresentationMode::LayeredBitmap
    };
    let windows = create_three_boxes(hierarchy.desktop_root_hwnd, &positions, presentation)
        .map_err(|e| e.to_string())?;
    let mut d2d = is_d2d.then(|| init_d2d_surfaces(&windows)).transpose()?;

    let mut driver = S2SceneDriver::new();
    let frame_times_ms = run_144hz_loop(&mut driver, d2d.as_mut())?;
    pump_pending_messages();

    let (z_order_valid, excluded_taskbar_alttab, not_cloaked) =
        verify_window_invariants(&windows, hierarchy.progman_hwnd)?;
    let (survived_win_d, alpha_corners_ok) =
        verify_win_d_and_alpha(&windows, hierarchy.progman_hwnd, is_d2d)?;
    let rtl_measured_width = measure_arabic_rtl_width(d2d.as_mut())?;
    windows[0].pump_messages_for(Duration::from_millis(400));
    let (idle_cpu_pct, idle_loop_wakeups, mem) = run_idle_window()?;

    drop(d2d);
    drop(windows);
    pump_pending_messages();

    let report = build_report(
        mode,
        &frame_times_ms,
        idle_cpu_pct,
        idle_loop_wakeups,
        mem,
        (
            z_order_valid,
            excluded_taskbar_alttab,
            not_cloaked,
            survived_win_d,
            alpha_corners_ok,
        ),
        rtl_measured_width,
    );
    print_child_result(&report);
    Ok(report)
}

fn build_report(
    mode: &str,
    frame_times_ms: &[f64],
    idle_cpu_pct: f64,
    idle_loop_wakeups: u32,
    mem: deskr_platform::ProcessMetricsSnapshot,
    flags: (bool, bool, bool, bool, bool),
    rtl_measured_width: f32,
) -> ChildMetrics {
    let (mean_ms, p95_ms, max_ms) = summarize_ms(frame_times_ms);
    let mib = 1024.0 * 1024.0;
    ChildMetrics {
        mode: mode.to_owned(),
        private_ws_mb: mem.private_working_set_bytes as f64 / mib,
        working_set_mb: mem.working_set_bytes as f64 / mib,
        commit_mb: mem.commit_bytes as f64 / mib,
        frame_mean_ms: mean_ms,
        frame_p95_ms: p95_ms,
        frame_max_ms: max_ms,
        idle_cpu_pct,
        idle_loop_wakeups,
        z_order_valid: flags.0,
        excluded_taskbar_alttab: flags.1,
        not_cloaked: flags.2,
        survived_win_d: flags.3,
        alpha_corners_ok: flags.4,
        rtl_measured_width,
    }
}

fn create_three_boxes(
    root_hwnd: isize,
    positions: &[(i32, i32); 3],
    presentation: SurfacePresentationMode,
) -> Result<Vec<DesktopLayerWindow>, PlatformError> {
    let mut windows = Vec::with_capacity(3);
    for (idx, &(x, y)) in positions.iter().enumerate() {
        let cfg = DesktopWindowConfig {
            title: format!("deskr_s2_box_{idx}"),
            x,
            y,
            width: BOX_W as i32,
            height: BOX_H as i32,
            presentation,
            corner_radius_px: 12,
        };
        windows.push(DesktopLayerWindow::create(root_hwnd, &cfg)?);
    }
    Ok(windows)
}

fn init_d2d_surfaces(windows: &[DesktopLayerWindow]) -> Result<(D2dRenderer, Vec<u64>), String> {
    let mut renderer = D2dRenderer::new().map_err(|e| e.to_string())?;
    let mut ids = Vec::with_capacity(windows.len());
    for win in windows {
        let cfg = SurfaceConfig {
            width: BOX_W as u32,
            height: BOX_H as u32,
            dpi: win.current_dpi().max(96) as f32,
            premultiplied_alpha: true,
        };
        let id = renderer
            .create_surface(NativeSurfaceHandle(win.raw_hwnd()), cfg)
            .map_err(|e| e.to_string())?;
        ids.push(id);
    }
    Ok((renderer, ids))
}

fn run_144hz_loop(
    driver: &mut S2SceneDriver,
    mut d2d: Option<&mut (D2dRenderer, Vec<u64>)>,
) -> Result<Vec<f64>, String> {
    let mut times = Vec::with_capacity(FRAMES_144HZ);
    let dt = 1.0 / 144.0;
    for frame in 0..FRAMES_144HZ {
        let t0 = Instant::now();
        let scenes = driver.step_frame(frame, dt);
        if let Some((renderer, ids)) = d2d.as_deref_mut() {
            for (idx, &surf_id) in ids.iter().enumerate() {
                let _stats = renderer
                    .render_frame(surf_id, &scenes[idx])
                    .map_err(|e| e.to_string())?;
            }
        }
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        pump_pending_messages();
    }
    Ok(times)
}

fn verify_window_invariants(
    windows: &[DesktopLayerWindow],
    progman_hwnd: isize,
) -> Result<(bool, bool, bool), String> {
    let mut z_ok = true;
    let mut ex_ok = true;
    let mut cloak_ok = true;
    for w in windows {
        z_ok &= w.z_order_placement(progman_hwnd).is_desktop_layer_valid();
        ex_ok &= w.is_excluded_from_taskbar_and_alttab();
        cloak_ok &= !w.is_cloaked().map_err(|e| e.to_string())?;
    }
    Ok((z_ok, ex_ok, cloak_ok))
}

fn verify_corner_alpha(hwnd: isize, is_d2d: bool) -> bool {
    let corner = capture_window_pixel_rgba(hwnd, 1, 1).ok();
    let inside_radius = capture_window_pixel_rgba(hwnd, 15, 15).ok();
    let tab_accent = capture_window_pixel_rgba(hwnd, 40, 50).ok();
    match (corner, inside_radius, tab_accent) {
        (Some((0, 0, 0, _)), Some(in_px), Some((0, 120, 212, _))) if is_d2d => {
            in_px.0 > 0 || in_px.1 > 0 || in_px.2 > 0
        }
        (Some(c), Some(in_px), Some(_)) if !is_d2d => {
            (c.0 > 0 || c.1 > 0 || c.2 > 0) && (in_px.0 > 0 || in_px.1 > 0 || in_px.2 > 0)
        }
        _ => false,
    }
}

fn verify_win_d_and_alpha(
    windows: &[DesktopLayerWindow],
    progman_hwnd: isize,
    is_d2d: bool,
) -> Result<(bool, bool), String> {
    toggle_desktop_win_d().map_err(|e| e.to_string())?;
    windows[0].pump_messages_for(Duration::from_millis(250));
    let during_ok = windows.iter().all(|w| {
        w.is_valid_and_visible() && w.z_order_placement(progman_hwnd).is_desktop_layer_valid()
    });
    let alpha_ok = verify_corner_alpha(windows[0].raw_hwnd(), is_d2d);
    toggle_desktop_win_d().map_err(|e| e.to_string())?;
    windows[0].pump_messages_for(Duration::from_millis(250));
    let after_ok = windows.iter().all(|w| {
        w.is_valid_and_visible() && w.z_order_placement(progman_hwnd).is_desktop_layer_valid()
    });
    Ok((during_ok && after_ok, alpha_ok))
}

fn measure_arabic_rtl_width(d2d: Option<&mut (D2dRenderer, Vec<u64>)>) -> Result<f32, String> {
    let Some((renderer, _)) = d2d else {
        return Ok(0.0);
    };
    let req = TextRequest {
        text: "مرحبا deskr 2026 - الصناديق الذكية ١٢:٣٠".to_owned(),
        bounds: Rect::new(0.0, 0.0, 360.0, 32.0),
        style: TextStyle {
            direction: TextDirection::Rtl,
            locale: "ar".to_owned(),
            ..TextStyle::default()
        },
        single_line: true,
    };
    let metrics = renderer
        .measure_text(&req, 96.0)
        .map_err(|e| e.to_string())?;
    Ok(metrics.width)
}

fn run_idle_window() -> Result<(f64, u32, deskr_platform::ProcessMetricsSnapshot), String> {
    let pid = std::process::id();
    let tid = current_os_thread_id();
    println!("IDLE_START pid={pid} tid={tid}");
    let _ = std::io::stdout().flush();

    let t0 = Instant::now();
    let m0 = sample_current_process_metrics().map_err(|e| e.to_string())?;
    let wakeups = wait_idle_pumping_messages(Duration::from_secs(IDLE_DURATION_SECS));
    let m1 = sample_current_process_metrics().map_err(|e| e.to_string())?;
    let elapsed_100ns = t0.elapsed().as_secs_f64() * 10_000_000.0;
    let delta_cpu = m1
        .total_cpu_time_100ns()
        .saturating_sub(m0.total_cpu_time_100ns()) as f64;
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get) as f64;
    let cpu_pct = if elapsed_100ns > 0.0 {
        (delta_cpu / (elapsed_100ns * cpus)) * 100.0
    } else {
        0.0
    };
    Ok((cpu_pct, wakeups, m1))
}

fn summarize_ms(samples: &[f64]) -> (f64, f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
    let p95_idx = ((sorted.len() as f64) * 0.95).ceil() as usize;
    let p95 = sorted[p95_idx.min(sorted.len() - 1)];
    let max = sorted.last().copied().unwrap_or(0.0);
    (mean, p95, max)
}

fn print_child_result(r: &ChildMetrics) {
    println!(
        "S2_RESULT mode={} pws_mb={:.3} ws_mb={:.3} commit_mb={:.3} mean_ms={:.3} p95_ms={:.3} max_ms={:.3} idle_cpu_pct={:.3} wakeups={} z_ok={} ex_ok={} not_cloaked={} win_d={} alpha_corners={} rtl_w={:.2}",
        r.mode,
        r.private_ws_mb,
        r.working_set_mb,
        r.commit_mb,
        r.frame_mean_ms,
        r.frame_p95_ms,
        r.frame_max_ms,
        r.idle_cpu_pct,
        r.idle_loop_wakeups,
        r.z_order_valid,
        r.excluded_taskbar_alttab,
        r.not_cloaked,
        r.survived_win_d,
        r.alpha_corners_ok,
        r.rtl_measured_width
    );
}
