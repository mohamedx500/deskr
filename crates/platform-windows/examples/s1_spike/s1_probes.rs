//! Spike S1 live desktop-layer window probes on `WinSta0\Default`.

use std::time::{Duration, Instant};

use deskr_platform::PlatformError;
use deskr_platform_windows::desktop_attach::{
    current_thread_desktop_name, spawn_on_default_desktop,
};
use deskr_platform_windows::desktop_hierarchy::detect_desktop_hierarchy;
use deskr_platform_windows::desktop_window::{
    DesktopLayerWindow, DesktopWindowConfig, pump_pending_messages,
};
use deskr_platform_windows::shell_watcher::ShellWatcherWindow;

use crate::invariants::com_toggle_desktop;

/// Measured Spike S1 desktop-layer probe results.
#[derive(Debug)]
pub struct S1ProbeReport {
    pub thread_desktop: String,
    pub topology: String,
    pub progman_hwnd: isize,
    pub defview_hwnd: Option<isize>,
    pub listview_hwnd: Option<isize>,
    pub workerw_hwnd: Option<isize>,
    pub create_ms: f64,
    pub z_order_valid: bool,
    pub window_z_index: Option<usize>,
    pub progman_z_index: Option<usize>,
    pub lowest_app_z_index: Option<usize>,
    pub excluded_taskbar_alttab: bool,
    pub not_cloaked: bool,
    pub survived_win_d: bool,
    pub win_d_z_valid_after_toggle: bool,
    pub win_events_observed: u32,
    pub dpi_changed_count: u32,
    pub dpi_after_synthetic_change: u32,
}

pub fn run_s1_probes() -> Result<S1ProbeReport, PlatformError> {
    let thread_desktop = current_thread_desktop_name()?;
    let hierarchy = detect_desktop_hierarchy()?;
    let watcher = ShellWatcherWindow::create()?;

    let t0 = Instant::now();
    let cfg = DesktopWindowConfig::default();
    let window = DesktopLayerWindow::create(hierarchy.desktop_root_hwnd, &cfg)?;
    let create_ms = t0.elapsed().as_secs_f64() * 1000.0;

    window.pump_messages_for(Duration::from_millis(120));
    let z = window.z_order_placement(hierarchy.progman_hwnd);
    let excluded = window.is_excluded_from_taskbar_and_alttab();
    let not_cloaked = !window.is_cloaked()?;
    let (survived_win_d, win_d_z_valid_after_toggle) =
        verify_win_d_survival(&window, hierarchy.progman_hwnd)?;
    let (dpi_count, last_dpi) = verify_dpi_change(&window)?;

    // Deterministically trigger cross-process WINEVENT_OUTOFCONTEXT events.
    if let Ok(exe) = std::env::current_exe()
        && let Ok(child) = spawn_on_default_desktop(&exe, &["--probe-window"])
    {
        let _ = child.wait_timeout(2000);
    }
    window.pump_messages_for(Duration::from_millis(80));

    let win_events = watcher.win_event_counts().total;
    drop(window);
    drop(watcher);

    let report = S1ProbeReport {
        thread_desktop,
        topology: format!("{:?}", hierarchy.topology),
        progman_hwnd: hierarchy.progman_hwnd,
        defview_hwnd: hierarchy.defview_hwnd,
        listview_hwnd: hierarchy.listview_hwnd,
        workerw_hwnd: hierarchy.workerw_hwnd,
        create_ms,
        z_order_valid: z.is_desktop_layer_valid(),
        window_z_index: z.window_index,
        progman_z_index: z.progman_index,
        lowest_app_z_index: z.lowest_visible_app_index,
        excluded_taskbar_alttab: excluded,
        not_cloaked,
        survived_win_d,
        win_d_z_valid_after_toggle,
        win_events_observed: win_events,
        dpi_changed_count: dpi_count,
        dpi_after_synthetic_change: last_dpi,
    };
    validate_s1_report(&report)?;
    Ok(report)
}

fn verify_win_d_survival(
    window: &DesktopLayerWindow,
    progman_hwnd: isize,
) -> Result<(bool, bool), PlatformError> {
    com_toggle_desktop()?;
    window.pump_messages_for(Duration::from_millis(300));
    let alive_during = window.is_valid_and_visible();
    let z_during = window.z_order_placement(progman_hwnd);

    com_toggle_desktop()?;
    window.pump_messages_for(Duration::from_millis(300));
    let alive_after = window.is_valid_and_visible();
    let z_after = window.z_order_placement(progman_hwnd);

    Ok((
        alive_during && alive_after,
        z_during.is_desktop_layer_valid() && z_after.is_desktop_layer_valid(),
    ))
}

fn verify_dpi_change(window: &DesktopLayerWindow) -> Result<(u32, u32), PlatformError> {
    let _orig_dpi = window.current_dpi();
    window.dispatch_synthetic_dpi_change(144, (120, 120, 600, 450))?;
    pump_pending_messages();
    let scaled_bounds = window.bounds()?;
    let (dpi_count, last_dpi, _, _) = window.state_snapshot();
    if scaled_bounds != (120, 120, 600, 450) {
        return Err(PlatformError::OperationFailed(format!(
            "WM_DPICHANGED did not resize window to suggested rect: {scaled_bounds:?}"
        )));
    }
    window.dispatch_synthetic_dpi_change(96, (120, 120, 440, 340))?;
    pump_pending_messages();
    Ok((dpi_count, last_dpi))
}

fn validate_s1_report(r: &S1ProbeReport) -> Result<(), PlatformError> {
    if !r.z_order_valid || !r.excluded_taskbar_alttab || !r.not_cloaked {
        return Err(PlatformError::OperationFailed(format!(
            "S1 window invariants failed: {r:?}"
        )));
    }
    if !r.survived_win_d || !r.win_d_z_valid_after_toggle {
        return Err(PlatformError::OperationFailed(format!(
            "S1 Win+D survival failed: {r:?}"
        )));
    }
    if r.dpi_changed_count == 0 || r.dpi_after_synthetic_change != 144 {
        return Err(PlatformError::OperationFailed(format!(
            "S1 WM_DPICHANGED verification failed: {r:?}"
        )));
    }
    if r.win_events_observed == 0 {
        return Err(PlatformError::OperationFailed(
            "S1 WINEVENT_OUTOFCONTEXT delivered 0 events".into(),
        ));
    }
    Ok(())
}
