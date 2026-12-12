//! Classification helpers for `WM_SETTINGCHANGE`, `WM_POWERBROADCAST`, and `WM_WTSSESSION_CHANGE`.

use deskr_platform::{DesktopLifecycleEvent, SettingChangeKind};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
    UnregisterPowerSettingNotification,
};
use windows::Win32::System::SystemServices::{
    GUID_CONSOLE_DISPLAY_STATE, GUID_POWER_SAVING_STATUS, GUID_SESSION_USER_PRESENCE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE,
    PostMessageW, SendMessageW, WM_DISPLAYCHANGE, WM_POWERBROADCAST, WM_SETTINGCHANGE,
    WTS_CONSOLE_CONNECT, WTS_REMOTE_CONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};

pub(crate) const SETTING_KINDS: [SettingChangeKind; 8] = [
    SettingChangeKind::WorkArea,
    SettingChangeKind::HighContrast,
    SettingChangeKind::ReducedMotion,
    SettingChangeKind::Transparency,
    SettingChangeKind::Theme,
    SettingChangeKind::Wallpaper,
    SettingChangeKind::DpiOrScale,
    SettingChangeKind::Other,
];

pub(crate) const fn setting_kind_bit(kind: SettingChangeKind) -> u8 {
    match kind {
        SettingChangeKind::WorkArea => 1 << 0,
        SettingChangeKind::HighContrast => 1 << 1,
        SettingChangeKind::ReducedMotion => 1 << 2,
        SettingChangeKind::Transparency => 1 << 3,
        SettingChangeKind::Theme => 1 << 4,
        SettingChangeKind::Wallpaper => 1 << 5,
        SettingChangeKind::DpiOrScale => 1 << 6,
        SettingChangeKind::Other => 1 << 7,
    }
}

pub(crate) struct PowerNotifyGuard(Vec<HPOWERNOTIFY>);

impl PowerNotifyGuard {
    pub(crate) fn register(hwnd: HWND) -> Self {
        let mut handles = Vec::with_capacity(3);
        for guid in [
            GUID_CONSOLE_DISPLAY_STATE,
            GUID_POWER_SAVING_STATUS,
            GUID_SESSION_USER_PRESENCE,
        ] {
            // SAFETY: Registers `hwnd` for event-driven OS display-state and battery-saver broadcasts.
            if let Ok(h) = unsafe {
                RegisterPowerSettingNotification(HANDLE(hwnd.0), &guid, DEVICE_NOTIFY_WINDOW_HANDLE)
            } && !h.is_invalid()
            {
                handles.push(h);
            }
        }
        Self(handles)
    }
}

impl Drop for PowerNotifyGuard {
    fn drop(&mut self) {
        for h in self.0.drain(..) {
            // SAFETY: Unregisters power notification handles created in `PowerNotifyGuard::register`.
            let _ = unsafe { UnregisterPowerSettingNotification(h) };
        }
    }
}

pub(crate) fn read_setting_string(lparam: LPARAM) -> Option<String> {
    if lparam.0 == 0 {
        return None;
    }
    let mut ptr = lparam.0 as *const u16;
    let mut len = 0usize;
    while len < 128 {
        // SAFETY: `WM_SETTINGCHANGE` passes a NUL-terminated UTF-16 string in `lparam` when non-null.
        if unsafe { *ptr } == 0 {
            break;
        }
        // SAFETY: Advances within the NUL-terminated string bounded to 128 chars.
        ptr = unsafe { ptr.add(1) };
        len += 1;
    }
    // SAFETY: Slice covers `len` valid UTF-16 code units before the NUL terminator.
    let slice = unsafe { std::slice::from_raw_parts(lparam.0 as *const u16, len) };
    Some(String::from_utf16_lossy(slice))
}

/// Maps `WM_SETTINGCHANGE` string payloads to [`SettingChangeKind`].
#[must_use]
pub fn classify_setting_change(name: Option<&str>) -> SettingChangeKind {
    let Some(raw) = name else {
        return SettingChangeKind::Other;
    };
    if raw.eq_ignore_ascii_case("SPI_SETWORKAREA") || raw.eq_ignore_ascii_case("WorkArea") {
        SettingChangeKind::WorkArea
    } else if raw.eq_ignore_ascii_case("ImmersiveColorSet")
        || raw.eq_ignore_ascii_case("WindowsThemeElement")
        || raw.eq_ignore_ascii_case("ColorizationColor")
    {
        SettingChangeKind::Theme
    } else if raw.eq_ignore_ascii_case("Wallpaper")
        || raw.eq_ignore_ascii_case("SPI_SETDESKWALLPAPER")
    {
        SettingChangeKind::Wallpaper
    } else if raw.eq_ignore_ascii_case("HighContrast") {
        SettingChangeKind::HighContrast
    } else if raw.eq_ignore_ascii_case("SPI_SETCLIENTAREAANIMATION") {
        SettingChangeKind::ReducedMotion
    } else if raw.eq_ignore_ascii_case("UserPreferencesMask") {
        SettingChangeKind::Transparency
    } else if raw.eq_ignore_ascii_case("DesktopDPI")
        || raw.eq_ignore_ascii_case("WindowMetrics")
        || raw.eq_ignore_ascii_case("TextScaleFactor")
    {
        SettingChangeKind::DpiOrScale
    } else {
        SettingChangeKind::Other
    }
}

/// Maps `WM_POWERBROADCAST` `wParam` codes to [`DesktopLifecycleEvent`].
#[must_use]
pub const fn classify_power_event(wparam: u32) -> Option<DesktopLifecycleEvent> {
    match wparam {
        PBT_APMSUSPEND => Some(DesktopLifecycleEvent::PowerSuspend),
        PBT_APMRESUMEAUTOMATIC => Some(DesktopLifecycleEvent::PowerResume),
        _ => None,
    }
}

pub(crate) fn classify_power_broadcast(
    wparam: u32,
    lparam: LPARAM,
) -> Option<DesktopLifecycleEvent> {
    if let Some(ev) = classify_power_event(wparam) {
        return Some(ev);
    }
    if wparam != PBT_POWERSETTINGCHANGE || lparam.0 == 0 {
        return None;
    }
    // SAFETY: `WM_POWERBROADCAST(PBT_POWERSETTINGCHANGE)` passes a valid `POWERBROADCAST_SETTING` pointer.
    let setting = unsafe { &*(lparam.0 as *const POWERBROADCAST_SETTING) };
    if setting.DataLength < 4 {
        return None;
    }
    // SAFETY: `DataLength >= 4` guarantees a 4-byte `DWORD` payload at `setting.Data`.
    let dword = unsafe { u32::from_ne_bytes(*(setting.Data.as_ptr().cast::<[u8; 4]>())) };
    if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
        Some(DesktopLifecycleEvent::PowerSettingChanged {
            display_off: Some(dword == 0),
            battery_saver: None,
        })
    } else if setting.PowerSetting == GUID_POWER_SAVING_STATUS {
        Some(DesktopLifecycleEvent::PowerSettingChanged {
            display_off: None,
            battery_saver: Some(dword != 0),
        })
    } else if setting.PowerSetting == GUID_SESSION_USER_PRESENCE {
        (dword == 0).then_some(DesktopLifecycleEvent::UserActivityResumed)
    } else {
        None
    }
}

/// Maps `WM_WTSSESSION_CHANGE` `wParam` codes to [`DesktopLifecycleEvent`].
#[must_use]
pub const fn classify_wts_event(wparam: u32, is_remote: bool) -> Option<DesktopLifecycleEvent> {
    match wparam {
        WTS_SESSION_LOCK => Some(DesktopLifecycleEvent::SessionLocked),
        WTS_SESSION_UNLOCK => Some(DesktopLifecycleEvent::SessionUnlocked),
        WTS_REMOTE_CONNECT => Some(DesktopLifecycleEvent::RemoteSessionChanged { is_remote: true }),
        WTS_REMOTE_DISCONNECT | WTS_CONSOLE_CONNECT => {
            Some(DesktopLifecycleEvent::RemoteSessionChanged { is_remote })
        }
        _ => None,
    }
}

pub(crate) fn send_synthetic_lifecycle_test_messages(hwnd: HWND) {
    use windows::Win32::Foundation::WPARAM;
    let theme: Vec<u16> = "ImmersiveColorSet"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: Posts/sends synthetic lifecycle messages to own `LifecycleMonitor` `HWND` for unit tests.
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_DISPLAYCHANGE, WPARAM(32), LPARAM(0));
        let _ = SendMessageW(
            hwnd,
            WM_SETTINGCHANGE,
            Some(WPARAM(0)),
            Some(LPARAM(theme.as_ptr() as isize)),
        );
        let _ = SendMessageW(
            hwnd,
            WM_POWERBROADCAST,
            Some(WPARAM(PBT_APMSUSPEND as usize)),
            Some(LPARAM(0)),
        );
        let _ = SendMessageW(
            hwnd,
            WM_POWERBROADCAST,
            Some(WPARAM(PBT_APMRESUMEAUTOMATIC as usize)),
            Some(LPARAM(0)),
        );
    }
}
