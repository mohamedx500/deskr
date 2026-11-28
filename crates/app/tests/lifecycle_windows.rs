//! Integration tests for M1.3 desktop-layer window lifecycle, DPI, Peek, `Win+D`, and monitor events.
#![cfg(windows)]
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

use anyhow::Context;
use deskr_core::{BoxId, BoxPlacement, RectDip, SnapConfig, WorkspaceState};
use deskr_host::{HostLifecycleState, LifecycleSurfaceAdapter, handle_lifecycle_event};
use deskr_platform::{
    DesktopHost, DesktopLifecycleEvent, DesktopSessionProbe, MonitorTopologyProvider,
    SettingChangeKind, SurfacePresentationMode,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_session::{HostWakeupSignal, set_excluded_from_peek_raw};
use deskr_platform_windows::desktop_surface::toggle_desktop_win_d;
use deskr_platform_windows::desktop_window::DesktopWindowConfig;
use deskr_platform_windows::desktop_window_state::{
    count_deskr_windows_on_current_desktop, wait_idle_pumping_messages,
};
use deskr_platform_windows::icon_visibility::{DesktopStateGuard, read_desktop_icon_state};
use deskr_platform_windows::lifecycle_monitor::LifecycleMonitor;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{NativeSurfaceHandle, RendererBackend, SurfaceConfig};

#[test]
fn live_desktop_layer_window_lifecycle_peek_noactivate_dpi_and_wind() -> anyhow::Result<()> {
    let _desk = ensure_default_desktop_on_current_thread()?;
    let _state_guard = DesktopStateGuard::capture()?;
    assert_eq!(
        read_desktop_icon_state()?.registry_hide_icons.unwrap_or(0),
        0
    );
    let before_windows = count_deskr_windows_on_current_desktop();

    let host = WindowsDesktopHost;
    let hierarchy = host.detect_desktop_hierarchy()?;
    let monitors = host.enumerate_monitors()?;
    assert!(!monitors.is_empty());
    assert!(host.is_input_desktop_default()?);
    let _remote = host.is_remote_session();
    host.set_efficiency_mode(true)?;
    host.set_efficiency_mode(false)?;

    let wakeup = HostWakeupSignal::new()?;
    let monitor = LifecycleMonitor::create(Some(wakeup.notifier()))?;
    let (win_tx, win_rx) = mpsc::channel();
    let mut manager = WindowsDesktopManager::new(Some(win_tx), Some(wakeup.notifier()));
    let mut renderer = D2dRenderer::new_warp()?;

    let box_id = BoxId(1);
    let created = manager.sync_boxes(
        hierarchy.desktop_root_hwnd,
        &[(box_id, sample_window_config())],
    )?;
    assert_eq!(created, vec![box_id]);
    verify_window_properties_and_dpi(
        &manager,
        &mut renderer,
        box_id,
        hierarchy.progman_hwnd,
        &win_rx,
    )?;
    verify_wind_and_lifecycle_monitor(&manager, &monitor, hierarchy.progman_hwnd, box_id)?;
    verify_lifecycle_state_adapter_contract(&monitors)?;

    drop(renderer);
    drop(manager);
    drop(monitor);
    let _ = wait_idle_pumping_messages(Duration::from_millis(20));
    assert!(count_deskr_windows_on_current_desktop() <= before_windows);
    Ok(())
}

fn sample_window_config() -> DesktopWindowConfig {
    DesktopWindowConfig {
        title: "deskr_m1_3_lifecycle_probe".to_owned(),
        x: -32_000,
        y: -32_000,
        width: 300,
        height: 200,
        presentation: SurfacePresentationMode::DirectComposition,
        corner_radius_px: 12,
    }
}

fn verify_window_properties_and_dpi(
    manager: &WindowsDesktopManager,
    renderer: &mut D2dRenderer,
    box_id: BoxId,
    progman_hwnd: isize,
    win_rx: &mpsc::Receiver<DesktopLifecycleEvent>,
) -> anyhow::Result<()> {
    let win = manager.get(box_id).context("missing box window")?;
    set_excluded_from_peek_raw(win.raw_hwnd(), true)?;
    assert!(win.probe_mouse_no_activate());
    assert!(win.is_excluded_from_taskbar_and_alttab());
    assert!(win.z_order_placement(progman_hwnd).is_desktop_layer_valid());

    let sid = renderer.create_surface(
        NativeSurfaceHandle(win.raw_hwnd()),
        SurfaceConfig {
            width: 300,
            height: 200,
            dpi: 96.0,
            premultiplied_alpha: true,
        },
    )?;

    win.dispatch_synthetic_dpi_change(144, (-32_000, -32_000, -31_550, -31_700))?;
    assert_eq!(win.corner_radius_px(), 18);
    let dpi_events: Vec<DesktopLifecycleEvent> = win_rx.try_iter().collect();
    assert!(matches!(
        dpi_events.first(),
        Some(DesktopLifecycleEvent::DpiChanged { dpi: 144, .. })
    ));
    renderer.resize_surface(sid, 450, 300, 144.0)?;
    renderer.commit_batch()?;
    Ok(())
}

fn verify_wind_and_lifecycle_monitor(
    manager: &WindowsDesktopManager,
    monitor: &LifecycleMonitor,
    progman_hwnd: isize,
    box_id: BoxId,
) -> anyhow::Result<()> {
    let win = manager.get(box_id).context("missing box window")?;
    assert!(win.is_valid_and_visible());
    assert!(win.z_order_placement(progman_hwnd).is_desktop_layer_valid());
    if std::env::var("DESKR_LIVE_WIND_TEST").as_deref() == Ok("1") {
        toggle_desktop_win_d()?;
        let _ = wait_idle_pumping_messages(Duration::from_millis(200));
        assert!(win.is_valid_and_visible());
        assert!(win.z_order_placement(progman_hwnd).is_desktop_layer_valid());
        toggle_desktop_win_d()?;
        let _ = wait_idle_pumping_messages(Duration::from_millis(200));
    }

    monitor.dispatch_synthetic_events_for_test();
    let _ = wait_idle_pumping_messages(Duration::from_millis(220));
    let events = monitor.drain_events();
    assert!(events.contains(&DesktopLifecycleEvent::DisplayChanged));
    assert!(events.contains(&DesktopLifecycleEvent::SettingChanged(
        SettingChangeKind::Theme
    )));
    assert!(events.contains(&DesktopLifecycleEvent::PowerSuspend));
    assert!(events.contains(&DesktopLifecycleEvent::PowerResume));
    Ok(())
}

struct StubAdapter(Vec<deskr_core::MonitorDescriptor>);

impl LifecycleSurfaceAdapter for StubAdapter {
    fn detect_hierarchy(
        &self,
    ) -> Result<deskr_platform::DesktopHierarchyInfo, deskr_platform::PlatformError> {
        WindowsDesktopHost.detect_desktop_hierarchy()
    }
    fn enumerate_monitors(
        &self,
    ) -> Result<Vec<deskr_core::MonitorDescriptor>, deskr_platform::PlatformError> {
        Ok(self.0.clone())
    }
    fn set_desktop_icons_visible(
        &mut self,
        _visible: bool,
    ) -> Result<(), deskr_platform::PlatformError> {
        Ok(())
    }
    fn reattach_or_recreate_boxes(
        &mut self,
        _root: isize,
        _ws: &WorkspaceState,
        _pl: &BTreeMap<BoxId, BoxPlacement>,
        _mon: &[deskr_core::MonitorDescriptor],
    ) -> Result<(), deskr_platform::PlatformError> {
        Ok(())
    }
    fn apply_placements(
        &mut self,
        _pl: &BTreeMap<BoxId, BoxPlacement>,
        _mon: &[deskr_core::MonitorDescriptor],
    ) -> Result<(), deskr_platform::PlatformError> {
        Ok(())
    }
    fn resize_box_dpi(
        &mut self,
        _hwnd: isize,
        _dpi: u32,
        _r: deskr_core::RectI32,
    ) -> Result<(), deskr_platform::PlatformError> {
        Ok(())
    }
    fn verify_z_order(&mut self, _progman: isize) -> Result<(), deskr_platform::PlatformError> {
        Ok(())
    }
    fn set_efficiency_mode(&self, _enabled: bool) -> Result<(), deskr_platform::PlatformError> {
        Ok(())
    }
}

fn verify_lifecycle_state_adapter_contract(
    monitors: &[deskr_core::MonitorDescriptor],
) -> anyhow::Result<()> {
    let mut state = HostLifecycleState::default();
    let mut adapter = StubAdapter(monitors.to_vec());
    let mut ws = WorkspaceState::default();
    ws.default_layouts.insert(
        BoxId(1),
        BoxPlacement {
            monitor_id: monitors[0].stable_id.clone(),
            rect_dip: RectDip {
                x: 20.0,
                y: 20.0,
                width: 280.0,
                height: 180.0,
            },
            z_order: 0,
            frozen: false,
            rolled_up: false,
            visible: true,
            ..BoxPlacement::default()
        },
    );
    let snap = SnapConfig::default();
    state.initialize(&adapter, &ws, &snap)?;
    handle_lifecycle_event(
        &mut state,
        DesktopLifecycleEvent::SessionEnding,
        &mut adapter,
        &ws,
        &snap,
        true,
        false,
    )?;
    assert!(state.shutdown_requested);
    Ok(())
}
