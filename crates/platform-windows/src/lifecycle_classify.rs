//! Classification helpers for `WM_SETTINGCHANGE`, `WM_POWERBROADCAST`, and `WM_WTSSESSION_CHANGE`.

use deskr_platform::{DesktopLifecycleEvent, SettingChangeKind};
use windows::Win32::Foundation::LPARAM;
use windows::Win32::UI::WindowsAndMessaging::{
    PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, WTS_CONSOLE_CONNECT, WTS_REMOTE_CONNECT,
    WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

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
