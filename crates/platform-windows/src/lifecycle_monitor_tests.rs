use super::*;
use crate::desktop_window_state::wait_idle_pumping_messages;
use std::time::Duration;
use windows::Win32::UI::WindowsAndMessaging::{
    PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, WTS_REMOTE_CONNECT, WTS_SESSION_LOCK,
};

#[test]
fn classifies_setting_power_and_wts_events() {
    assert_eq!(
        classify_setting_change(Some("ImmersiveColorSet")),
        SettingChangeKind::Theme
    );
    assert_eq!(
        classify_setting_change(Some("SPI_SETWORKAREA")),
        SettingChangeKind::WorkArea
    );
    assert_eq!(
        classify_power_event(PBT_APMSUSPEND),
        Some(DesktopLifecycleEvent::PowerSuspend)
    );
    assert_eq!(
        classify_power_event(PBT_APMRESUMEAUTOMATIC),
        Some(DesktopLifecycleEvent::PowerResume)
    );
    assert_eq!(
        classify_wts_event(WTS_SESSION_LOCK, false),
        Some(DesktopLifecycleEvent::SessionLocked)
    );
    assert_eq!(
        classify_wts_event(WTS_REMOTE_CONNECT, true),
        Some(DesktopLifecycleEvent::RemoteSessionChanged { is_remote: true })
    );
}

#[test]
fn burst_coalescing_preserves_distinct_setting_change_kinds() {
    let monitor = LifecycleMonitor::create(None).expect("LifecycleMonitor::create");
    let hwnd = HWND(monitor.raw_hwnd() as *mut std::ffi::c_void);
    let workarea: Vec<u16> = "WorkArea\0".encode_utf16().collect();
    let theme: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();

    // SAFETY: Sends synthetic WM_SETTINGCHANGE messages to our own LifecycleMonitor HWND.
    unsafe {
        let _ = SendMessageW(
            hwnd,
            WM_SETTINGCHANGE,
            Some(WPARAM(0)),
            Some(LPARAM(workarea.as_ptr() as isize)),
        );
        let _ = SendMessageW(
            hwnd,
            WM_SETTINGCHANGE,
            Some(WPARAM(0)),
            Some(LPARAM(workarea.as_ptr() as isize)),
        );
        let _ = SendMessageW(
            hwnd,
            WM_SETTINGCHANGE,
            Some(WPARAM(0)),
            Some(LPARAM(theme.as_ptr() as isize)),
        );
    }

    let _ = wait_idle_pumping_messages(Duration::from_millis(180));
    let events = monitor.drain_events();
    let workarea_count = events
        .iter()
        .filter(|e| **e == DesktopLifecycleEvent::SettingChanged(SettingChangeKind::WorkArea))
        .count();
    let theme_count = events
        .iter()
        .filter(|e| **e == DesktopLifecycleEvent::SettingChanged(SettingChangeKind::Theme))
        .count();
    assert_eq!(workarea_count, 1, "events={events:?}");
    assert_eq!(theme_count, 1, "events={events:?}");
}
